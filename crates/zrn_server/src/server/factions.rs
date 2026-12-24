//! The durable roster binds members to server-owned account IDs.
//! Invitations belong only to the two live connection generations.
use super::{Host, WorldHost, Peer, Identity, OwnerId, Connection, stock};
use super::network_frame::{ConnectionPlayer, PacketKind};
use crate::persistence::runtime::Snapshot;
use std::collections::{HashMap,HashSet};
use std::io;

pub(super) const CHANNEL_BASE:u32=1<<30;

#[derive(Clone)]
struct Faction {
    channel:u32,
    title:String,
    owner:OwnerId,
    members:Vec<OwnerId>,
    tag:Option<(String,u32)>,
    invitations:HashMap<OwnerId,(Connection,Connection)>,
}
#[derive(Clone,Default)]
struct Roster {
    serial:u32,
    groups:Vec<Faction>,
}
pub(super) struct Book {
    checkpoint:Snapshot,
    roster:Roster,
    pub(super) dirty:bool,
}
pub(super) fn bit(b:&mut &[u8])->Option<bool> {
    let (&v,rest)=b.split_first()?;
    if v>1 {return None}
    *b=rest;
    Some(v!=0)
}
pub(super) fn text(b:&mut &[u8],low:usize,high:usize)->Option<String> {
    let s=std::str::from_utf8(stock::text(b,4*high)?).ok()?;
    ((low..=high).contains(&s.encode_utf16().count()) && !s.trim().is_empty()
        && !s.chars().any(char::is_control)).then(||s.to_owned())
}
pub(super) fn account<'a>(world:&'a WorldHost<'_>,id:OwnerId)->&'a str {
    world.records[&id].account.name.as_str()
}
pub(super) fn read_member(world:&WorldHost<'_>,b:&mut &[u8])->Option<OwnerId> {
    let (raw,rest)=b.split_first_chunk::<8>()?;
    *b=rest;
    let id=OwnerId(u64::from_be_bytes(*raw));
    let name=stock::text(b,256)?;
    (world.records.get(&id)?.account.name.as_bytes()==name).then_some(id)
}
pub(super) fn put_member(out:&mut Vec<u8>,world:&WorldHost<'_>,id:OwnerId) {
    out.extend(id.0.to_be_bytes());
    stock::utf(out,account(world,id).as_bytes());
}
fn tag(b:&mut &[u8])->Option<Option<(String,u32)>> {
    if !bit(b)? {return Some(None)}
    let name=text(b,1,4)?;
    let [a,b,g,r]=stock::int(b)?.to_be_bytes();
    // ColorInfo limits the three color components to a minimum of 0.19.
    Some(Some((name,u32::from_be_bytes([a,b.max(48),g.max(48),r.max(48)]))))
}
fn put_tag(out:&mut Vec<u8>,tag:&Option<(String,u32)>) {
    out.push(u8::from(tag.is_some()));
    if let Some((name,color))=tag {
        stock::utf(out,name.as_bytes());
        out.extend(color.to_be_bytes());
    }
}
impl Faction {
    fn contains(&self,id:OwnerId)->bool {
        self.owner==id || self.members.contains(&id)
    }
    fn sync(&self,world:&WorldHost<'_>)->Vec<u8> {
        let mut out=PacketKind::FactionSync.start_packet();
        stock::utf(&mut out,self.title.as_bytes());
        stock::utf(&mut out,account(world,self.owner).as_bytes());
        out.extend((self.members.len() as u16).to_be_bytes());
        for &id in &self.members {stock::utf(&mut out,account(world,id).as_bytes())}
        put_tag(&mut out,&self.tag);
        out
    }
    fn change_owner(&mut self,owner:OwnerId) {
        self.members.retain(|member|*member!=owner);
        self.members.push(self.owner);
        self.owner=owner;
        self.invitations.clear();
    }
}
impl Roster {
    fn member(&self,id:OwnerId)->Option<&Faction> {
        self.groups.iter().find(|group|group.contains(id))
    }
    fn encode(&self,world:&WorldHost<'_>)->Vec<u8> {
        let mut out=b"FCT1".to_vec();
        out.extend(self.serial.to_be_bytes());
        out.extend((self.groups.len() as u32).to_be_bytes());
        for group in &self.groups {
            out.extend(group.channel.to_be_bytes());
            stock::utf(&mut out,group.title.as_bytes());
            put_member(&mut out,world,group.owner);
            put_tag(&mut out,&group.tag);
            out.extend((group.members.len() as u32).to_be_bytes());
            for &id in &group.members {put_member(&mut out,world,id)}
        }
        out
    }
    fn decode(world:&WorldHost<'_>,b:&[u8])->Option<Self> {
        if b.is_empty() {return Some(Self::default())}
        let mut b=b.strip_prefix(b"FCT1")?;
        let serial=stock::int(&mut b)?;
        let count=stock::int(&mut b)? as usize;
        if serial>=CHANNEL_BASE || count>world.records.len() {return None}
        let mut used=HashSet::new();
        let mut groups=Vec::new();
        let mut names=HashSet::new();
        let mut tags=HashSet::new();
        let mut previous=CHANNEL_BASE;
        for _ in 0..count {
            let channel=stock::int(&mut b)?;
            let title=text(&mut b,3,15)?;
            let owner=read_member(world,&mut b)?;
            let tag=tag(&mut b)?;
            let size=stock::int(&mut b)? as usize;
            if channel<=previous || channel>CHANNEL_BASE+serial || !names.insert(title.clone())
                || !used.insert(owner) || size>world.records.len()
                || tag.as_ref().is_some_and(|(s,_)|!tags.insert(s.clone())) {return None}
            let mut members=Vec::new();
            for _ in 0..size {
                let id=read_member(world,&mut b)?;
                if !used.insert(id) {return None}
                members.push(id);
            }
            groups.push(Faction {channel,title,owner,members,tag,invitations:HashMap::new()});
            previous=channel;
        }
        b.is_empty().then_some(Self {serial,groups})
    }
}
impl Book {
    pub(super) fn open(world:&WorldHost<'_>)->io::Result<Self> {
        let checkpoint=Snapshot::open(world.app.store(),"factions-v1".to_owned())?;
        let roster=Roster::decode(world,checkpoint.image())
            .ok_or_else(||io::Error::other("invalid faction roster or changed account binding"))?;
        Ok(Self {checkpoint,roster,dirty:true})
    }
    pub(super) fn membership(&self) -> impl Iterator<Item=(OwnerId,u32)> + '_ {
        self.roster.groups.iter().flat_map(|g| {
            std::iter::once(g.owner).chain(g.members.iter().copied()).map(move |id|(id,g.channel))
        })
    }
    pub(super) fn channel(&self,id:OwnerId)->Option<u32> {
        self.roster.member(id).map(|f|f.channel)
    }
    pub(super) fn disconnected(&mut self,link:Connection) {
        for group in &mut self.roster.groups {
            let before=group.invitations.len();
            group.invitations.retain(|_,pair|pair.0!=link && pair.1!=link);
            self.dirty |= group.invitations.len()!=before;
        }
    }
    pub(super) fn project(&self,lua:&mlua::Lua,api:&mlua::Table,world:&WorldHost<'_>)->mlua::Result<()> {
        let rows=lua.create_table()?;
        if world.pack.assets.settings.faction {
            for (i,f) in self.roster.groups.iter().enumerate() {
                let row=lua.create_table()?;
                row.raw_set("channel",f.channel)?;
                row.raw_set("name",f.title.as_str())?;
                row.raw_set("owner",account(world,f.owner))?;
                if let Some((name,color))=&f.tag {
                    row.raw_set("tag",name.as_str())?;
                    row.raw_set("color",*color as i32)?;
                }
                let members=f.members.iter().map(|&id|account(world,id));
                row.raw_set("members",lua.create_sequence_from(members)?)?;
                let invites=f.invitations.keys().map(|&id|account(world,id));
                row.raw_set("invites",lua.create_sequence_from(invites)?)?;
                rows.raw_set(i+1,row)?;
            }
        }
        api.raw_get::<mlua::Function>("projectFactions")?.call::<()>(rows)
    }
}

enum Request {
    Create(String,String),
    Invite(String,String,String,Option<bool>),
    Remove(String,String),
    Transfer(String,String),
    ChangeTag(String,(String,u32)),
    Rename(String,String),
    Disband(String),
    Stats(Identity,[u8;2]),
}
impl Request {
    fn parse(peer:&Peer,kind:u8,mut b:&[u8])->Option<Self> {
        let request=match kind {
            245|246=>{
                let title=text(&mut b,3,15)?;
                let host=text(&mut b,1,32)?;
                let guest=text(&mut b,1,32)?;
                Self::Invite(title,host,guest,if kind==246 {Some(bit(&mut b)?)} else {None})
            }
            247=>Self::Remove(text(&mut b,3,15)?,text(&mut b,1,32)?),
            248=>Self::Transfer(text(&mut b,3,15)?,text(&mut b,1,32)?),
            249=>Self::ChangeTag(text(&mut b,3,15)?,tag(&mut b)??),
            250=>Self::Rename(text(&mut b,3,15)?,text(&mut b,3,15)?),
            251=>Self::Disband(text(&mut b,3,15)?),
            252=>Self::Create(text(&mut b,3,15)?,text(&mut b,1,32)?),
            254=>Self::Stats(ConnectionPlayer::parse(peer,&mut b)?.player(),
                [u8::from(bit(&mut b)?),u8::from(bit(&mut b)?)]),
            _=>return None,
        };
        b.is_empty().then_some(request)
    }
}
fn stats(id:Identity,flags:[u8;2])->Vec<u8> {
    let mut frame=PacketKind::FactionStats.start_packet();
    ConnectionPlayer::write(id,&mut frame);
    frame.extend(flags);
    frame
}
fn fields(packet:PacketKind,values:&[&str])->Vec<u8> {
    let mut frame=packet.start_packet();
    for value in values {stock::utf(&mut frame,value.as_bytes());}
    frame
}
fn chat(channel:u32,join:bool)->Vec<u8> {
    if join {
        let mut f=PacketKind::PlayerJoinChat.start_packet();
        f.extend(4u32.to_be_bytes());
        f.extend(0u16.to_be_bytes());
        f.extend(channel.to_be_bytes());
        f.push(0);
        f
    } else {
        let mut f=PacketKind::PlayerLeaveChat.start_packet();
        f.extend(channel.to_be_bytes());
        f.extend(4u32.to_be_bytes());
        f
    }
}
struct Publication {
    recipient:Option<Connection>,
    packets:Vec<Vec<u8>>,
}
impl Host<'_> {
    fn faction_player(&self,name:&str)->Option<(Identity,Connection)> {
        self.live.iter().find_map(|p| {
            let id=p.active()?;
            (account(&self.world,id.owner)==name).then_some((id,p.link))
        })
    }
    fn can_own_faction(&self,who:OwnerId)->bool {
        let settings=&self.world.pack.assets.settings;
        settings.faction && (settings.faction_days==0
            || self.survival.summary(who).is_some_and(|(hours,_)|hours>=f64::from(settings.faction_days)*24.))
    }
    fn plan_faction(&self,id:Identity,link:Connection,roster:&mut Roster,request:Request)->Option<Publication> {
        let actor=id.owner;
        let mut result=Publication {recipient:None,packets:Vec::new()};
        let index=|name:&str|roster.groups.iter().position(|f|f.title==name);
        match request {
            Request::Create(title,name)=>{
                if name!=account(&self.world,actor) || !self.can_own_faction(actor)
                    || roster.member(actor).is_some() || index(&title).is_some()
                    || roster.serial>=CHANNEL_BASE-1 {return None}
                roster.serial+=1;
                let f=Faction {channel:CHANNEL_BASE+roster.serial,title,owner:actor,
                    members:Vec::new(),tag:None,invitations:HashMap::new()};
                result.packets.push(f.sync(&self.world));
                for other in &mut roster.groups {other.invitations.remove(&actor);}
                roster.groups.push(f);
            }
            Request::Invite(title,host,guest,answer)=>{
                let guest=crate::native_methods::migrated_9f4828e7dfdbc8f17f90(&Some(guest.as_str()))?;
                let n=index(&title)?;
                let (sender,source)=self.faction_player(&host)?;
                let (target,dest)=self.faction_player(guest)?;
                if sender.owner!=roster.groups[n].owner || roster.member(target.owner).is_some() {return None}
                let group=&mut roster.groups[n];
                let names=[title.as_str(),host.as_str(),guest];
                if let Some(accept)=answer {
                    if link!=dest || actor!=target.owner || group.invitations.get(&actor)!=Some(&(source,dest)) {
                        return None
                    }
                    if accept {
                        group.members.push(actor);
                        result.packets.push(group.sync(&self.world));
                        for other in &mut roster.groups {other.invitations.remove(&actor);}
                    } else { group.invitations.remove(&actor); }
                    let mut response=fields(PacketKind::FactionAccept,&names);
                    response.push(u8::from(accept));
                    result.packets.push(response);
                } else {
                    if link!=source || actor!=sender.owner {return None}
                    group.invitations.insert(target.owner,(source,dest));
                    result.recipient=Some(dest);
                    result.packets.push(fields(PacketKind::FactionInvite,&names));
                }
            }
            Request::Remove(title,name)=>{
                let name=crate::native_methods::migrated_eca734848ec9cc93fc17(&Some(name.as_str()))?;
                let n=index(&title)?;
                let f=&mut roster.groups[n];
                let m=f.members.iter().position(|&m|account(&self.world,m)==name)?;
                if actor!=f.owner && actor!=f.members[m] {return None}
                f.members.remove(m);
                result.packets.push(f.sync(&self.world));
            }
            Request::Transfer(title,name)=>{
                let name=crate::native_methods::migrated_eca734848ec9cc93fc17(&Some(name.as_str()))?;
                let n=index(&title)?;
                let (new,_)=self.faction_player(name)?;
                if roster.groups[n].owner!=actor || new.owner==actor || !self.can_own_faction(new.owner)
                    || roster.member(new.owner).is_some_and(|other|other.title!=title) {return None}
                for other in &mut roster.groups {other.invitations.remove(&new.owner);}
                let group=&mut roster.groups[n];
                group.change_owner(new.owner);
                result.packets.push(group.sync(&self.world));
            }
            Request::ChangeTag(title,next)=>{
                let n=index(&title)?;
                let incoming=crate::native_methods::migrated_4ee2b8638044792624c0(&Some(next.0.as_str()))?;
                if roster.groups.iter().any(|g|g.title!=title && g.tag.as_ref().is_some_and(|t|t.0==incoming)) {
                    return None
                }
                let group=&mut roster.groups[n];
                if group.owner!=actor || group.members.len()+1<self.world.pack.assets.settings.faction_tag_players as usize {
                    return None
                }
                group.tag=Some((next.0,crate::native_methods::migrated_bea95f1824f51631b3d5(&(next.1 as i32)) as u32));
                result.packets.push(group.sync(&self.world));
            }
            Request::Rename(title,next)=>{
                let n=index(&title)?;
                if roster.groups[n].owner!=actor || index(&next).is_some() {return None}
                result.packets.push(fields(PacketKind::FactionChangeTitle,&[&title,&next]));
                roster.groups[n].title=next;
                roster.groups[n].invitations.clear();
            }
            Request::Disband(title)=>{
                let n=index(&title)?;
                if roster.groups[n].owner!=actor {return None}
                roster.groups.remove(n);
                result.packets.push(fields(PacketKind::FactionDisband,&[&title]));
            }
            Request::Stats(..)=>return None,
        }
        Some(result)
    }

    pub(super) fn faction_packet(&mut self,i:usize,kind:u8,b:&[u8],ms:u64)->io::Result<bool> {
        let peer=&mut self.live[i];
        let Some(actor)=peer.active() else {return Ok(false)};
        if !self.world.pack.assets.settings.faction {return Ok(true)}
        if b.len()>384 {return Ok(false)}
        if peer.faction_until>ms.saturating_add(2000) {return Ok(true)}
        peer.faction_until=peer.faction_until.max(ms).saturating_add(500);
        let Some(request)=Request::parse(peer,kind,b) else {return Ok(false)};
        let link=peer.link;
        if let Request::Stats(player,flags)=request {
            if player.owner!=actor.owner {return Ok(false)}
            peer.faction_flags=Some(flags);
            self.send_to_clients(Some(link),None,&stats(actor,flags));
            return Ok(true)
        }
        let mut staged=self.factions.roster.clone();
        let Some(out)=self.plan_faction(actor,link,&mut staged,request) else {return Ok(true)};
        let image=staged.encode(&self.world);
        self.factions.checkpoint.save(self.world.app.store(),image)?;
        let old=std::mem::replace(&mut self.factions.roster,staged);
        self.factions.dirty=true;
        for peer in &mut self.live {
            let Some(id)=peer.active() else {continue};
            if out.recipient.is_none_or(|dest|dest==peer.link) {
                for frame in &out.packets {peer.send_to_connection(frame.clone());}
            }
            if self.world.pack.assets.settings.streams&32!=0 {
                let was=old.member(id.owner).map(|f|f.channel);
                let now=self.factions.channel(id.owner);
                if was!=now {
                    if let Some(channel)=was {peer.notify(chat(channel,false))}
                    if let Some(channel)=now {peer.notify(chat(channel,true))}
                }
            }
        }
        self.refresh_map_groups();
        Ok(true)
    }
    pub(super) fn faction_entry(&mut self,i:usize) {
        let settings=&self.world.pack.assets.settings;
        if !settings.faction {return}
        let Some(id)=self.live[i].active() else {return};
        for group in &self.factions.roster.groups {
            self.live[i].notify(group.sync(&self.world));
            if group.contains(id.owner) && settings.streams&32!=0 {
                self.live[i].notify(chat(group.channel,true));
            }
        }
        let flags:Vec<_>=self.live.iter().filter_map(|p|Some(stats(p.active()?,p.faction_flags?))).collect();
        for frame in flags {self.live[i].notify(frame)}
    }
}
