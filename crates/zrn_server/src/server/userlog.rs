//! The local operator owns this journal. A packet cannot supply an
//! issuer, edit the checkpoint or see another account's records.
use super::{Host,WorldHost,OwnerId,clock,factions,stock};
use crate::persistence::runtime::Snapshot;
use std::{io,time::{SystemTime,UNIX_EPOCH}};

const TYPES:[&str;8]=["AdminLog","Kicked","Banned","DupeItem","LuaChecksum","WarningPoint","UnauthorizedPacket","SuspiciousActivity"];
const MAX_ROWS:usize=16384;
const MAX_BYTES:usize=1024*1024;
#[derive(Clone)]
struct Entry {
    owner:OwnerId,
    kind:u8,
    text:String,
    issuer:String,
    amount:i32,
    stamp:i64,
}
fn userlog_date(stamp:i64)->Option<String> {
    let f=clock::Clock::calendar_fields(stamp)?;
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}",f[1],f[2]+1,f[5],f[11],f[12],f[13]))
}
fn present(s:&str,limit:usize)->bool {
    !s.trim().is_empty() && s.len()<=limit && !s.chars().any(char::is_control)
}
fn read_entries(world:&WorldHost<'_>,mut bytes:&[u8])->Option<Vec<Entry>> {
    if bytes.is_empty() {return Some(Vec::new())}
    bytes=bytes.strip_prefix(b"UL01")?;
    let count=stock::int(&mut bytes)? as usize;
    if count>MAX_ROWS {return None}
    let mut entries=Vec::with_capacity(count);
    for _ in 0..count {
        let owner=factions::read_member(world,&mut bytes)?;
        let (&kind,tail)=bytes.split_first()?;
        TYPES.get(kind as usize)?;
        bytes=tail;
        let text=std::str::from_utf8(stock::text(&mut bytes,2048)?).ok()?;
        let issuer=std::str::from_utf8(stock::text(&mut bytes,256)?).ok()?;
        if !present(text,2048) || !present(issuer,256) {return None}
        let amount=i32::try_from(stock::int(&mut bytes)?).ok()?;
        if amount<1 {return None}
        let (raw,tail)=bytes.split_first_chunk::<8>()?;
        let stamp=i64::from_be_bytes(*raw);
        userlog_date(stamp)?;
        bytes=tail;
        entries.push(Entry{owner,kind,text:text.to_owned(),issuer:issuer.to_owned(),amount,stamp});
    }
    bytes.is_empty().then_some(entries)
}
pub(super) struct Book {
    checkpoint:Snapshot,
    rows:Vec<Entry>,
}
impl Book {
    pub(super) fn open(world:&WorldHost<'_>)->io::Result<Self> {
        let checkpoint=Snapshot::open(world.app.store(),"userlog-v1".to_owned())?;
        let rows=read_entries(world,checkpoint.image())
            .ok_or_else(||io::Error::other("invalid user log or changed account binding"))?;
        Ok(Self{checkpoint,rows})
    }
    fn publish_entries(&mut self,world:&WorldHost<'_>,next:Vec<Entry>)->io::Result<bool> {
        if next.len()>MAX_ROWS {return Ok(false)}
        let mut image=b"UL01".to_vec();
        image.extend((next.len() as u32).to_be_bytes());
        for row in &next {
            factions::put_member(&mut image,world,row.owner);
            image.push(row.kind);
            stock::utf(&mut image,row.text.as_bytes());
            stock::utf(&mut image,row.issuer.as_bytes());
            image.extend(row.amount.to_be_bytes());
            image.extend(row.stamp.to_be_bytes());
        }
        if image.len()>MAX_BYTES {return Ok(false)}
        self.checkpoint.save(world.app.store(),image)?;
        self.rows=next;
        Ok(true)
    }
    fn record(&mut self,world:&WorldHost<'_>,owner:OwnerId,kind:u8,text:&str,issuer:&str,amount:i32)->io::Result<bool> {
        if TYPES.get(kind as usize).is_none() || !present(text,2048) || !present(issuer,256) || amount<1 {
            return Ok(false)
        }
        let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        let stamp=i64::try_from(now.as_millis()).map_err(io::Error::other)?;
        if userlog_date(stamp).is_none() {return Ok(false)}
        let mut next=self.rows.clone();
        let found=next.iter_mut().find(|row|row.owner==owner && row.kind==kind && match kind {
            3|4=>true,
            1|2|6|7=>row.text==text && row.issuer==issuer,
            _=>false,
        });
        if let Some(row)=found {
            let Some(n)=row.amount.checked_add(1) else {return Ok(false)};
            row.amount=n;
            row.stamp=stamp;
            row.text=text.to_owned();
        } else {
            next.push(Entry{owner,kind,text:text.to_owned(),issuer:issuer.to_owned(),amount,stamp});
        }
        self.publish_entries(world,next)
    }
    fn remove_entries(&mut self,world:&WorldHost<'_>,owner:OwnerId,filter:Option<(&str,&str)>)->io::Result<bool> {
        let mut next=self.rows.clone();
        next.retain(|row|row.owner!=owner || filter.is_some_and(|(kind,text)|{
            TYPES[row.kind as usize]!=kind || row.text!=text
        }));
        if next.len()==self.rows.len() {return Ok(false)}
        self.publish_entries(world,next)
    }
}
impl Host<'_> {
    pub(super) fn console_userlog(&mut self,args:&[&str])->io::Result<bool> {
        let [verb,user,body @ ..]=args else {return Ok(false)};
        let Some(id)=self.world.account_id(user) else {return Ok(false)};
        let owner=OwnerId(id as u64);
        match (*verb,body) {
            ("userlog",[])=>{
                for row in self.userlog.rows.iter().filter(|r|r.owner==owner) {
                    eprintln!("{:?} {} {} {:?} x{} by {:?}",factions::account(&self.world,owner),
                        userlog_date(row.stamp).unwrap_or_default(),TYPES[row.kind as usize],row.text,row.amount,row.issuer);
                }
                Ok(true)
            }
            ("adduserlog",[text])=>self.userlog.record(&self.world,owner,0,text,"Server",1),
            ("addwarningpoint",[amount,text])=>{
                let Ok(n)=amount.parse::<i32>() else {return Ok(false)};
                self.userlog.record(&self.world,owner,5,text,"Server",n)
            }
            ("removeuserlog",[kind,text])=>self.userlog.remove_entries(&self.world,owner,Some((kind,text))),
            ("clearuserlog",[])=>self.userlog.remove_entries(&self.world,owner,None),
            _=>Ok(false),
        }
    }
}
