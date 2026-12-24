//! Each request belongs to the current connection's enrolled account.
//! An operator may answer once. No client can supply an administrator
//! identity or obtain another player's mailbox through an empty author.
use super::{Host,WorldHost,OwnerId,MAX_NOTIFICATIONS,stock,factions};
use super::network_frame::PacketKind;
use crate::persistence::runtime::Snapshot;
use std::io;

const LIMIT:usize=1024*1024;
const PER_OWNER:usize=12;
const TEXT:usize=2048;
const CONSOLE:&str="Server";

#[derive(Clone)]
struct Post {
    id:u32,
    text:String,
    viewed:bool,
}
impl Post {
    fn valid(s:&str)->bool {
        s.len()<=TEXT && !s.trim().is_empty()
            && !s.chars().any(|c|c.is_control() && !matches!(c,'\n'|'\r'|'\t'))
    }
    fn write_post(&self,b:&mut Vec<u8>,author:&str) {
        stock::utf(b,author.as_bytes());
        stock::utf(b,self.text.as_bytes());
        b.extend(self.id.to_be_bytes());
        b.push(u8::from(self.viewed));
    }
    fn save_post(&self,b:&mut Vec<u8>) {
        b.extend(self.id.to_be_bytes());
        b.push(u8::from(self.viewed));
        stock::utf(b,self.text.as_bytes());
    }
    fn read_post(b:&mut &[u8],serial:u32,ids:&mut std::collections::HashSet<u32>)->Option<Self> {
        let id=stock::int(b)?;
        if id==0 || id>serial || !ids.insert(id) {return None}
        let viewed=factions::bit(b)?;
        let text=std::str::from_utf8(stock::text(b,TEXT)?).ok()?;
        Self::valid(text).then(||Self{id,viewed,text:text.to_owned()})
    }
}
#[derive(Clone)]
struct Ticket { owner:OwnerId, question:Post, answer:Option<Post> }
#[derive(Clone,Default)]
struct Inbox { serial:u32, rows:Vec<Ticket> }
impl Inbox {
    fn new_post(&mut self,text:&str)->Option<Post> {
        if !Post::valid(text) || self.serial>=i32::MAX as u32 {return None}
        self.serial+=1;
        Some(Post{id:self.serial,text:text.to_owned(),viewed:false})
    }
    fn add_ticket(&mut self,owner:OwnerId,text:&str)->bool {
        if self.rows.iter().filter(|row|row.owner==owner).count()>=PER_OWNER {return false}
        let Some(question)=self.new_post(text) else {return false};
        self.rows.push(Ticket{owner,question,answer:None});
        true
    }
    fn encode_inbox(&self,world:&WorldHost<'_>)->Vec<u8> {
        let mut b=b"TKT1".to_vec();
        b.extend(self.serial.to_be_bytes());
        b.extend((self.rows.len() as u32).to_be_bytes());
        for t in &self.rows {
            factions::put_member(&mut b,world,t.owner);
            t.question.save_post(&mut b);
            b.push(u8::from(t.answer.is_some()));
            if let Some(a)=&t.answer {a.save_post(&mut b)}
        }
        b
    }
    fn decode_inbox(world:&WorldHost<'_>,data:&[u8])->Option<Self> {
        if data.is_empty() {return Some(Self::default())}
        let mut b=data.strip_prefix(b"TKT1")?;
        let serial=stock::int(&mut b)?;
        let count=stock::int(&mut b)? as usize;
        if serial>i32::MAX as u32 || count>world.records.len()*PER_OWNER {return None}
        let mut ids=std::collections::HashSet::new();
        let mut counts=std::collections::HashMap::<OwnerId,usize>::new();
        let mut rows=Vec::new();
        let mut last=0;
        for _ in 0..count {
            let owner=factions::read_member(world,&mut b)?;
            let n=counts.entry(owner).or_default();
            *n+=1;
            if *n>PER_OWNER {return None}
            let question=Post::read_post(&mut b,serial,&mut ids)?;
            if last>=question.id {return None}
            last=question.id;
            let answer=if factions::bit(&mut b)? {
                let a=Post::read_post(&mut b,serial,&mut ids)?;
                if a.id<=question.id {return None}
                Some(a)
            } else {None};
            rows.push(Ticket{owner,question,answer});
        }
        b.is_empty().then_some(Self{serial,rows})
    }
    fn tickets_for(&self,id:OwnerId)->impl Iterator<Item=&Ticket> {
        self.rows.iter().filter(move |t| t.owner==id)
    }
    fn ticket_list(&self,world:&WorldHost<'_>,owner:OwnerId)->Vec<u8> {
        let mut b=PacketKind::ViewTickets.start_packet();
        b.extend((self.tickets_for(owner).count() as u32).to_be_bytes());
        for t in self.tickets_for(owner) {
            t.question.write_post(&mut b,factions::account(world,owner));
            b.push(u8::from(t.answer.is_some()));
            if let Some(a)=&t.answer {a.write_post(&mut b,CONSOLE)}
        }
        b
    }
    fn operator_action(&mut self,kind:&str,id:u32,body:&[&str])->Option<OwnerId> {
        let i=self.rows.iter().position(|t| t.question.id==id)?;
        let owner=self.rows[i].owner;
        match (kind,body) {
            ("ticket-answer",[text]) if self.rows[i].answer.is_none()=>{
                let answer=self.new_post(text)?;
                self.rows[i].question.viewed=true;
                self.rows[i].answer=Some(answer);
            }
            ("ticket-viewed",[])=>self.rows[i].question.viewed=true,
            ("ticket-close",[])=>{self.rows.remove(i);}
            _=>return None,
        }
        Some(owner)
    }
}
pub(super) struct Desk { checkpoint:Snapshot, inbox:Inbox }
impl Desk {
    pub(super) fn open(world:&WorldHost<'_>)->io::Result<Self> {
        let checkpoint=Snapshot::open(world.app.store(),"tickets-v1".to_owned())?;
        let inbox=Inbox::decode_inbox(world,checkpoint.image())
            .ok_or_else(||io::Error::other("invalid support ticket or changed account binding"))?;
        Ok(Self{checkpoint,inbox})
    }
    fn commit_inbox(&mut self,world:&WorldHost<'_>,next:Inbox)->io::Result<bool> {
        let image=next.encode_inbox(world);
        if image.len()>LIMIT {return Ok(false)}
        self.checkpoint.save(world.app.store(),image)?;
        self.inbox=next;
        Ok(true)
    }
}
enum Request<'a> { List, New(&'a str), Restricted }
impl<'a> Request<'a> {
    fn read_ticket(kind:u16,mut b:&'a [u8],username:&str)->Option<Self> {
        if kind==PacketKind::RemoveTicket as u16 {
            PacketKind::decode_remove_ticket(b)?;
            return Some(Self::Restricted)
        }
        if kind==PacketKind::ViewedTicket as u16 {
            PacketKind::decode_viewed_ticket(b,256)?;
            return Some(Self::Restricted)
        }
        if kind==PacketKind::AddTicket as u16 {
            let (author,text,answer_to)=PacketKind::decode_add_ticket(b,256,TEXT)?;
            return Some(if answer_to == -1 && author==username && Post::valid(text) {
                Self::New(text)
            } else {Self::Restricted}
            )
        }
        // The list request is asymmetric. Its reply is a counted list of posts.
        let author=std::str::from_utf8(stock::text(&mut b,256)?).ok()?;
        let value=if kind==PacketKind::ViewTickets as u16 && (author.is_empty() || author==username) {
            Self::List
        } else {Self::Restricted};
        b.is_empty().then_some(value)
    }
}
impl Host<'_> {
    pub(super) fn ticket_packet(&mut self,i:usize,kind:u16,b:&[u8],ms:u64)->io::Result<bool> {
        let peer=&mut self.live[i];
        let Some(actor)=peer.active() else {return Ok(false)};
        let owner=actor.owner;
        let Some(action)=Request::read_ticket(kind,b,factions::account(&self.world,owner)) else {
            return Ok(false)
        };
        if peer.overflow || peer.out.len()>=MAX_NOTIFICATIONS || ms<peer.ticket_until {return Ok(true)}
        peer.ticket_until=ms.saturating_add(1000);
        match action {
            Request::Restricted=>return Ok(true),
            Request::New(text)=>{
                let mut staged=self.tickets.inbox.clone();
                if staged.add_ticket(owner,text) && self.tickets.commit_inbox(&self.world,staged)? {
                    eprintln!("Support ticket {} received",self.tickets.inbox.serial);
                }
            }
            Request::List=>{}
        }
        peer.notify(self.tickets.inbox.ticket_list(&self.world,owner));
        Ok(true)
    }
    pub(super) fn console_ticket(&mut self,args:&[&str])->io::Result<bool> {
        if let ["tickets",filter @ ..]=args {
            let owner=match filter {
                []=>None,
                [name]=>{
                    let Some(id)=self.world.account_id(name) else {return Ok(false)};
                    Some(OwnerId(id as u64))
                }
                _=>return Ok(false),
            };
            for t in &self.tickets.inbox.rows {
                if owner.is_some_and(|id|id!=t.owner) {continue}
                eprintln!("ticket {} {:?} viewed={} {:?}",t.question.id,factions::account(&self.world,t.owner),
                    t.question.viewed,t.question.text);
                if let Some(a)=&t.answer {eprintln!("  reply {} {:?}",a.id,a.text);}
            }
            return Ok(true)
        }
        let [kind,number,body @ ..]=args else {return Ok(false)};
        let Ok(id)=number.parse::<u32>() else {return Ok(false)};
        let mut next=self.tickets.inbox.clone();
        let Some(owner)=next.operator_action(kind,id,body) else {return Ok(false)};
        if !self.tickets.commit_inbox(&self.world,next)? {return Ok(false)}
        for p in &mut self.live {
            if p.active().is_some_and(|id|id.owner==owner) && !p.overflow && p.out.len()<MAX_NOTIFICATIONS {
                p.notify(self.tickets.inbox.ticket_list(&self.world,owner));
            }
        }
        Ok(true)
    }
}
