//! Server-owned claims reference a pinned room and the full building footprint.
//! Client-supplied IDs select a claim. They confer no membership or ownership.
        use super::{Host, WorldHost, Peer, OwnerId, Connection, stock};
        use super::factions::{account,read_member,put_member,text,bit};
        use super::network_frame::{ConnectionPlayer,PacketKind};
        use crate::persistence::runtime::Snapshot;
use super::stock::Position;
use crate::world::{WALK_RADIUS, walk_bit};
use crate::server::survival;
use std::collections::{HashMap,HashSet};
use std::{io,time::{SystemTime,UNIX_EPOCH}};

pub(super) const CHANNEL_BASE:u32=1<<29;
type Tile=(i32,i32,i32);

fn wall_ms()->io::Result<u64> {
    let elapsed=SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    u64::try_from(elapsed.as_millis()).map_err(io::Error::other)
}
fn long(b:&mut &[u8])->Option<u64> {
    let (value,tail)=b.split_first_chunk::<8>()?;
    *b=tail;
    Some(u64::from_be_bytes(*value))
}
#[derive(Clone,Copy,PartialEq,Eq)]
struct Bounds {x:i32,y:i32,right:i32,bottom:i32}
impl Bounds {
    fn id(self)->i32 {
        let sum=self.x.wrapping_add(self.y);
        (sum.wrapping_mul(sum.wrapping_add(1))/2).wrapping_add(self.x)
    }
    fn contains(self,(x,y,_):Tile)->bool {
        (self.x..self.right).contains(&x) && (self.y..self.bottom).contains(&y)
    }
    fn overlaps(self,other:Self)->bool {
        self.x<other.right && other.x<self.right && self.y<other.bottom && other.y<self.bottom
    }
    fn geometry(w:&WorldHost<'_>,room:u64)->Option<(Self,u64,bool)> {
        let (building,[x,y,right,bottom],residential)=w.pack.room_geometry.claim_bounds(room)?;
        let r=Self{x:x.checked_sub(2)?,y:y.checked_sub(2)?,
            right:right.checked_add(2)?,bottom:bottom.checked_add(2)?};
        let [a,b,c]=w.pack.assets.spawn_tile();
        if r.id()==-1 || r.right.checked_sub(r.x)?<=4 || r.bottom.checked_sub(r.y)?<=4
            || r.contains((a,b,c)) {return None}
        Some((r,building,residential))
    }
}
// The negotiation is session state on the server's time-sync clock.
// Only the accumulated house score belongs in the durable house image.
#[derive(Clone,Copy,PartialEq,Eq)]
#[repr(u8)]
enum WarState { Ended=0, Started=1, Blocked=2, Refused=3, Claimed=4, Accepted=5, Canceled=6 }
impl WarState {
    fn requested(n:u32)->Option<Self> {
        match n {
            3=>Some(Self::Refused),4=>Some(Self::Claimed),
            5=>Some(Self::Accepted),6=>Some(Self::Canceled),_=>None,
        }
    }
    fn follows(self,previous:Self)->bool {
        matches!((previous,self),
            (Self::Claimed,Self::Accepted|Self::Refused|Self::Canceled)
            | (Self::Accepted,Self::Started) | (Self::Canceled,Self::Blocked))
    }
}
#[derive(Clone,Copy)]
struct War {
    attacker:OwnerId,
    state:WarState,
    deadline:u64,
}
impl War {
    fn frame(self,area:Bounds,w:&WorldHost<'_>)->Vec<u8> {
        let mut out=PacketKind::WarSync.start_packet();
        out.extend(area.id().to_be_bytes());
        stock::utf(&mut out,account(w,self.attacker).as_bytes());
        out.extend((self.state as u32).to_be_bytes());
        out.extend(self.deadline.to_be_bytes());
        out
    }
    fn ended(mut self)->Self {self.state=WarState::Ended; self}
}
struct WarRequest { house:i32, attacker:String, next:WarState }
impl WarRequest {
    fn read(mut b:&[u8])->Option<Self> {
        let house=stock::int(&mut b)? as i32;
        let attacker=text(&mut b,1,32)?;
        let next=WarState::requested(stock::int(&mut b)?)?;
        b.is_empty().then_some(Self{house,attacker,next})
    }
}
#[derive(Clone)]
struct House {
    room:u64,
    building:u64,
    area:Bounds,
    title:String,
    channel:u32,
    visited:u64,
    owner:OwnerId,
    members:Vec<OwnerId>,
    respawn:Vec<OwnerId>,
    // Only the host console can create a ticket without a sending peer.
    pending:HashMap<OwnerId,(Option<Connection>,Connection)>,
    points:i32,
    wars:Vec<War>,
}
impl House {
    fn member(&self,who:OwnerId)->bool {
        self.owner==who || self.members.contains(&who)
    }
    fn sync(&self,w:&WorldHost<'_>)->Vec<u8> {
        let mut packet=PacketKind::SafehouseSync.start_packet();
        stock::utf(&mut packet,self.title.as_bytes());
        stock::utf(&mut packet,account(w,self.owner).as_bytes());
        packet.extend((self.members.len() as i16).to_be_bytes());
        for &id in &self.members {stock::utf(&mut packet,account(w,id).as_bytes());}
        let r=self.area;
        for field in [r.x,r.y,r.right-r.x,r.bottom-r.y,self.points] {packet.extend(field.to_be_bytes());}
        packet.extend((self.respawn.len() as i16).to_be_bytes());
        for &id in &self.respawn {stock::utf(&mut packet,account(w,id).as_bytes());}
        packet
    }
    fn release(&self)->Vec<u8> {
        let mut packet=PacketKind::SafehouseRelease.start_packet();
        packet.extend(self.area.id().to_be_bytes());
        packet
    }
    fn invite(&self,w:&WorldHost<'_>,guest:OwnerId,inviter:&str,answer:Option<bool>)->Vec<u8> {
        let kind=if answer.is_some() {PacketKind::SafehouseAccept} else {PacketKind::SafehouseInvite};
        let mut packet=kind.start_packet();
        packet.extend(self.area.id().to_be_bytes());
        stock::utf(&mut packet,account(w,guest).as_bytes());
        stock::utf(&mut packet,inviter.as_bytes());
        if let Some(accept)=answer {packet.push(u8::from(accept))}
        packet
    }
    fn transfer(&mut self,who:OwnerId) {
        self.members.retain(|&id|id!=who);
        self.members.push(self.owner);
        self.owner=who;
        self.pending.clear();
    }
    fn remove_member(&mut self,who:OwnerId) {
        self.members.retain(|&id|id!=who);
        self.respawn.retain(|&id|id!=who);
    }
    fn set_respawn(&mut self,who:OwnerId,on:bool) {
        if !on {self.respawn.retain(|&id|id!=who)}
        else if !self.respawn.contains(&who) {self.respawn.push(who)}
    }
}
#[derive(Clone,Default)]
struct Claims {
    serial:u32,
    list:Vec<House>,
}
impl Claims {
    fn channel(&self,id:OwnerId)->Option<u32> {
        self.list.iter().find(|h|h.member(id)).map(|h|h.channel)
    }
    fn forget_invites(&mut self,id:OwnerId) {
        for h in &mut self.list {h.pending.remove(&id);}
    }
    fn encode(&self,w:&WorldHost<'_>)->Vec<u8> {
        let mut out=b"SH02".to_vec();
        out.extend(self.serial.to_be_bytes());
        out.extend((self.list.len() as u32).to_be_bytes());
        for h in &self.list {
            out.extend(h.channel.to_be_bytes());
            for value in [h.room,h.building,h.visited] {out.extend(value.to_be_bytes());}
            for value in [h.area.x,h.area.y,h.area.right,h.area.bottom] {out.extend(value.to_be_bytes());}
            stock::utf(&mut out,h.title.as_bytes());
            out.extend(h.points.to_be_bytes());
            put_member(&mut out,w,h.owner);
            for group in [&h.members,&h.respawn] {
                out.extend((group.len() as u32).to_be_bytes());
                for &id in group {put_member(&mut out,w,id);}
            }
        }
        out
    }
    fn decode(w:&WorldHost<'_>,bytes:&[u8])->Option<Self> {
        if bytes.is_empty() {return Some(Self::default())}
        let scored=bytes.starts_with(b"SH02");
        let mut b=if scored {&bytes[4..]} else {bytes.strip_prefix(b"SH01")?};
        let serial=stock::int(&mut b)?;
        let count=stock::int(&mut b)? as usize;
        if serial>=CHANNEL_BASE || count>w.records.len() {return None}
        let mut previous=CHANNEL_BASE;
        let mut list=Vec::<House>::new();
        let mut assigned=HashSet::new();
        for _ in 0..count {
            let channel=stock::int(&mut b)?;
            if channel<=previous || channel>CHANNEL_BASE+serial {return None}
            previous=channel;
            let room=long(&mut b)?;
            let (area,building,_)=Bounds::geometry(w,room)?;
            if building!=long(&mut b)? {return None}
            let visited=long(&mut b)?;
            for value in [area.x,area.y,area.right,area.bottom] {
                if value!=stock::int(&mut b)? as i32 {return None}
            }
            if list.iter().any(|h|h.area.overlaps(area) || h.area.id()==area.id() || h.building==building) {
                return None
            }
            let title=text(&mut b,1,128)?;
            let points=if scored {i32::try_from(stock::int(&mut b)?).ok()?} else {0};
            let owner=read_member(w,&mut b)?;
            if !assigned.insert(owner) {return None}
            let mut h=House {channel,room,building,area,title,owner,visited,points,wars:Vec::new(),
                members:Vec::new(),respawn:Vec::new(),pending:HashMap::new()};
            let size=stock::int(&mut b)? as usize;
            if size>=w.records.len() || size>=i16::MAX as usize {return None}
            for _ in 0..size {
                let id=read_member(w,&mut b)?;
                if !assigned.insert(id) {return None}
                h.members.push(id);
            }
            let flags=stock::int(&mut b)? as usize;
            if flags>size+1 {return None}
            for _ in 0..flags {
                let id=read_member(w,&mut b)?;
                if !h.member(id) || h.respawn.contains(&id) {return None}
                h.respawn.push(id);
            }
            list.push(h);
        }
        b.is_empty().then_some(Self{serial,list})
    }
}
pub(super) struct Book {
    checkpoint:Snapshot,
    claims:Claims,
    next_poll:u64,
    connected:HashMap<OwnerId,Connection>,
    war_groups:HashMap<OwnerId,u32>,
    clock_ms:u64,
    pub(super) dirty:bool,
}
impl Book {
    pub(super) fn open(app:&super::Application)->io::Result<Self> {
        Ok(Self {checkpoint:Snapshot::open(app.store(),"safehouses-v1".to_owned())?,
            claims:Claims::default(),next_poll:0,connected:HashMap::new(),dirty:true,
            war_groups:HashMap::new(),clock_ms:0})
    }
    pub(super) fn disconnected(&mut self,link:Connection) {
        self.connected.retain(|_,value|*value!=link);
        self.dirty=true;
        for h in &mut self.claims.list {
            h.pending.retain(|_,(from,to)|*from!=Some(link) && *to!=link);
        }
    }
    pub(super) fn set_war_groups(&mut self,groups:impl Iterator<Item=(OwnerId,u32)>) {
        self.war_groups.clear();
        self.war_groups.extend(groups);
    }
    fn war_access(&self,h:&House,owner:OwnerId)->bool {
        let Some(war)=h.wars.iter().find(|v|v.state==WarState::Started && self.clock_ms<v.deadline)
        else {return false};
        if owner==war.attacker {return true}
        self.war_groups.get(&owner).is_some_and(|channel|
            [war.attacker,h.owner].iter().any(|id|self.war_groups.get(id)==Some(channel)))
    }
    // Coordinates are relative to the same authoritative tile as the
    // walking window. Players already inside after a removal
    // may leave. No new entry is permitted through an intermediate tile.
    pub(super) fn excluded_tiles(&self,owner:OwnerId,here:Tile,disable_connected:bool)->u128 {
        let mut mask=0u128;
        for h in &self.claims.list {
            if h.member(owner) || self.war_access(h,owner)
                || disable_connected && self.connected.keys().any(|&id|h.member(id))
                || h.area.contains(here) || h.area.right <= here.0 - WALK_RADIUS
                || h.area.bottom <= here.1 - WALK_RADIUS || h.area.x > here.0 + WALK_RADIUS
                || h.area.y > here.1 + WALK_RADIUS {continue}
            for dy in -WALK_RADIUS..=WALK_RADIUS {
                for dx in -WALK_RADIUS..=WALK_RADIUS {
                    if h.area.contains((here.0+dx,here.1+dy,here.2)) {
                        mask |= walk_bit(dx, dy);
                    }
                }
            }
        }
        mask
    }
    pub(super) fn project_claims(&self,lua:&mlua::Lua,api:&mlua::Table,w:&WorldHost<'_>)->mlua::Result<()> {
        let list=lua.create_table()?;
        for (index,h) in self.claims.list.iter().enumerate() {
            let v=lua.create_table()?;
            v.raw_set("channel",h.channel)?;
            v.raw_set("id",h.area.id())?;
            v.raw_set("x",h.area.x)?;
            v.raw_set("y",h.area.y)?;
            v.raw_set("width",h.area.right-h.area.x)?;
            v.raw_set("height",h.area.bottom-h.area.y)?;
            v.raw_set("owner",account(w,h.owner))?;
            v.raw_set("title",h.title.as_str())?;
            v.raw_set("visited",h.visited)?;
            v.raw_set("points",h.points)?;
            let wars=lua.create_table()?;
            for (i,entry) in h.wars.iter().enumerate() {
                let record=lua.create_table()?;
                record.raw_set("account",account(w,entry.attacker))?;
                record.raw_set("ordinal",entry.state as u8)?;
                record.raw_set("remaining",entry.deadline.saturating_sub(self.clock_ms))?;
                wars.raw_set(i+1,record)?;
            }
            v.raw_set("wars",wars)?;
            let count=self.connected.keys().filter(|&&id|h.member(id)).count();
            v.raw_set("connected",count)?;
            for (name,members) in [("members",&h.members),("respawn",&h.respawn)] {
                v.raw_set(name,lua.create_sequence_from(members.iter().map(|&id|account(w,id)))?)?;
            }
            v.raw_set("invites",lua.create_sequence_from(h.pending.keys().map(|&id|account(w,id)))?)?;
            list.raw_set(index+1,v)?;
        }
        api.raw_get::<mlua::Function>("projectSafehouses")?.call::<()>(list)
    }
    pub(super) fn membership(&self) -> impl Iterator<Item=(OwnerId,u32)> + '_ {
        self.claims.list.iter().flat_map(|h| {
            std::iter::once(h.owner).chain(h.members.iter().copied()).map(move |id|(id,h.channel))
        })
    }
    pub(super) fn channel(&self,id:OwnerId)->Option<u32> {self.claims.channel(id)}
}
#[derive(Clone,Copy)]
pub(super) struct Destination {
    pub(super) place: Position,
    channel:u32,
    building:u64,
}
impl Destination {
    pub(super) fn coords(self)->[i32;3] {
        let (x,y,z)=self.place.tile();
        [x,y,z]
    }
}
impl WorldHost<'_> {
    fn can_respawn_at(&self,owner:OwnerId,house:&House,place:Position)->bool {
        let tile=place.tile();
        let (x,y,z)=tile;
        let world=self.app.world();
        if !house.area.contains(tile) || z!=0 || !self.map.landing((x,y))
            || self.power.room_key(tile).and_then(|r|self.pack.room_geometry.room_building(r))
                .zip(self.pack.room_geometry.room_building(house.room)).is_none_or(|(a,b)|a!=b)
            || !world.tile_exists(x,y,z) || world.on_stairs(tile) || world.occupied(tile)
            || self.records.iter().any(|(&other,r)|other!=owner && r.profile.as_ref().is_some_and(|p|p.position.tile()==tile))
            || world.live_entities().iter().any(|(_,_,row)|row.tile==tile && row.kind!=crate::world::EntityKind::Player)
        {return false}
        [(0,1),(1,0),(-1,0),(0,-1)].iter().any(|&(dx,dy)|world.trade_reachable(tile,(x+dx,y+dy,0)))
    }
    pub(super) fn respawn_current(&self,owner:OwnerId,destination:Destination)->bool {
        self.pack.assets.settings.safehouse_respawn && self.safehouses.claims.list.iter().any(|house|
            house.channel==destination.channel && house.building==destination.building && house.member(owner)
            && house.respawn.contains(&owner) && self.can_respawn_at(owner,house,destination.place))
    }
    pub(super) fn respawn_destination(&self,owner:OwnerId)->Option<Destination> {
        if !self.pack.assets.settings.safehouse_respawn {return None}
        let house=self.safehouses.claims.list.iter().rev()
            .find(|h|h.member(owner) && h.respawn.contains(&owner))?;
        let profile=self.records.get(&owner)?.profile.as_ref()?;
        let dormant;
        let body=if profile.body.is_empty() {
            dormant=self.app.store().character(owner).ok()??.1;
            &dormant
        } else {&profile.body};
        if !survival::dead(body).ok()? {return None}
        let b=house.area;
        // The stock client adds half the height to X and half the width to Y.
        // Constrain the fallback search to the interior of this same building.
        let cx=(b.x+(b.bottom-b.y)/2).clamp(b.x+2,b.right-3);
        let cy=(b.y+(b.right-b.x)/2).clamp(b.y+2,b.bottom-3);
        for radius in 0i32..=32 {
            for y in (cy-radius).max(b.y+2)..=(cy+radius).min(b.bottom-3) {
                for x in (cx-radius).max(b.x+2)..=(cx+radius).min(b.right-3) {
                    if (x-cx).abs().max((y-cy).abs())!=radius {continue}
                    let Ok(place)=crate::server::standing(&self.app,(x,y,0)) else {continue};
                    if self.can_respawn_at(owner,house,place) {
                        return Some(Destination{place,channel:house.channel,building:house.building})
                    }
                }
            }
        }
        None
    }
}
impl WorldHost<'_> {
    pub(super) fn restore_safehouses(&mut self)->io::Result<()> {
        self.safehouses.claims=Claims::decode(self,self.safehouses.checkpoint.image())
            .ok_or_else(||io::Error::other("invalid safehouse, changed account or building geometry"))?;
        Ok(())
    }
    pub(super) fn permits_loot(&self,peer:&Peer,tile:Tile)->bool {
        let Some(actor)=peer.active() else {return false};
        self.pack.assets.settings.safehouse_loot || self.safehouses.claims.list.iter()
            .all(|h|!h.area.contains(tile) || h.member(actor.owner) || self.safehouses.war_access(h,actor.owner))
    }
}

fn square(b:&mut &[u8])->Option<Tile> {
    fn component(input:&mut &[u8])->Option<i32> {
        let n=f32::from_bits(stock::int(input)?);
        (-32768.0..32768.0).contains(&n).then(||n.floor() as i32)
    }
    let tile=(component(b)?,component(b)?,component(b)?);
    (-32..=31).contains(&tile.2).then_some(tile)
}
enum Intent {
    Claim(String,Tile),
    Invite(i32,String,String,Option<bool>),
    Remove(i32,String),
    Owner(i32,String),
    Respawn(i32,String,bool),
    Title(i32,String),
    Release(i32),
}
impl Intent {
    fn parse(peer:&Peer,ordinal:u16,mut b:&[u8])->Option<Self> {
        let request=if ordinal==286 {
            let who=ConnectionPlayer::parse(peer,&mut b)?.player();
            if who.owner!=peer.active()?.owner {return None}
            Self::Claim(text(&mut b,1,128)?,square(&mut b)?)
        } else {
            let id=stock::int(&mut b)? as i32;
            if id==-1 {return None}
            match ordinal {
                279|280=>Self::Invite(id,text(&mut b,1,32)?,text(&mut b,1,32)?,
                    if ordinal==280 {Some(bit(&mut b)?)} else {None}),
                281=>Self::Remove(id,text(&mut b,1,32)?),
                282=>Self::Owner(id,text(&mut b,1,32)?),
                283=>Self::Respawn(id,text(&mut b,1,32)?,bit(&mut b)?),
                284=>Self::Title(id,text(&mut b,1,128)?),
                285=>Self::Release(id),
                _=>return None,
            }
        };
        b.is_empty().then_some(request)
    }
}
struct Publication {
    only:Option<Connection>,
    frames:Vec<Vec<u8>>,
}
fn channel_packet(channel:u32,join:bool)->Vec<u8> {
    let kind=if join {PacketKind::PlayerJoinChat} else {PacketKind::PlayerLeaveChat};
    let mut frame=kind.start_packet();
    if join {
        frame.extend(5u32.to_be_bytes());
        frame.extend(0u16.to_be_bytes());
        frame.extend(channel.to_be_bytes());
        frame.push(0);
    } else {
        frame.extend(channel.to_be_bytes());
        frame.extend(5u32.to_be_bytes());
    }
    frame
}
impl Host<'_> {
    fn safehouse_player(&self,name:&str)->Option<(OwnerId,Connection)> {
        self.live.iter().find_map(|peer| {
            let (id,_) = peer.inventory_actor(&self.world.app)?;
            (account(&self.world,id.owner)==name).then_some((id.owner,peer.link))
        })
    }
    fn can_claim(&self,id:OwnerId)->bool {
        let settings=&self.world.pack.assets.settings;
        settings.player_safehouse && self.survival.summary(id).is_some_and(|(hours,hp)|
            hp>0. && hours>=f64::from(settings.safehouse_days)*24.)
    }
    fn claim(&self,peer:&Peer,claims:&mut Claims,title:String,tile:Tile,now:u64)->Option<House> {
        let w=&self.world;
        let (actor,admission)=peer.inventory_actor(&w.app)?;
        let (_,pos,_)=w.viewer(peer)?;
        let here=pos.tile();
        if !self.can_claim(actor.owner) || claims.channel(actor.owner).is_some()
            || claims.serial>=CHANNEL_BASE-1 || self.fleet.occupied(peer.link).is_some()
            || !w.app.can_access(&admission,actor.owner,here)
            || w.power.indoors(here)!=Some(true) || w.power.indoors(tile)!=Some(true)
            || ![here,tile].iter().all(|t|peer.downloads.ground_visible((t.0.div_euclid(8),t.1.div_euclid(8)))) {
            return None
        }
        let room=w.power.room_key(tile)?;
        let geo=&w.pack.room_geometry;
        if geo.room_building(w.power.room_key(here)?)?!=geo.room_building(room)? {return None}
        let (area,building,residential)=Bounds::geometry(w,room)?;
        if !area.contains(here) || !area.contains(tile)
            || !residential && !w.pack.assets.settings.safehouse_nonresidential
            || claims.list.iter().any(|h|h.building==building || h.area.id()==area.id() || h.area.overlaps(area))
            || self.live.iter().any(|other|other.link!=peer.link
                && w.viewer(other).is_some_and(|(_,pos,_)|area.contains(pos.tile())))
            || self.population.occupied_tiles().any(|pos|area.contains(pos)) {return None}
        claims.serial+=1;
        claims.forget_invites(actor.owner);
        Some(House{room,building,area,title,channel:CHANNEL_BASE+claims.serial,
            owner:actor.owner,visited:now,members:Vec::new(),respawn:Vec::new(),pending:HashMap::new(),
            points:0,wars:Vec::new()})
    }
    fn plan_house(&self,peer:&Peer,claims:&mut Claims,request:Intent,now:u64)->Option<Publication> {
        let w=&self.world;
        let (actor,_)=peer.inventory_actor(&w.app)?;
        let who=actor.owner;
        if !self.survival.summary(who).is_some_and(|(_,hp)|hp>0.) {return None}
        let mut out=Publication{only:None,frames:Vec::new()};
        let locate=|key:i32|claims.list.iter().position(|h|h.area.id()==key);
        match request {
            Intent::Claim(title,tile)=>{
                let h=self.claim(peer,claims,crate::native_methods::migrated_d2d2212ef8b026b50121(&Some(title.as_str()))?.to_owned(),tile,now)?;
                out.frames.push(h.sync(w));
                claims.list.push(h);
            }
            Intent::Invite(key,guest,owner,answer)=>{
                let guest=crate::native_methods::migrated_3c7916bf69c321db75e1(&Some(guest.as_str()))?;
                let index=locate(key)?;
                let (recipient,dest)=self.safehouse_player(guest)?;
                if claims.channel(recipient).is_some() {return None}
                let h=&mut claims.list[index];
                if let Some(accept)=answer {
                    let &(from,to)=h.pending.get(&who)?;
                    if recipient!=who || dest!=peer.link || to!=dest {return None}
                    match from {
                        Some(link) if self.safehouse_player(&owner)==Some((h.owner,link))=>{},
                        None if owner=="admin"=>{},
                        _=>return None,
                    }
                    if accept {
                        if h.members.len()+2>i16::MAX as usize {return None}
                        h.members.push(who);
                    }
                    h.pending.remove(&who);
                    out.frames.push(h.sync(w));
                    out.frames.push(h.invite(w,who,&owner,Some(accept)));
                    if accept {claims.forget_invites(who);}
                } else {
                    let (sender,source)=self.safehouse_player(&owner)?;
                    if sender!=h.owner || sender!=who || source!=peer.link {return None}
                    h.pending.insert(recipient,(Some(source),dest));
                    out.only=Some(dest);
                    out.frames.push(h.invite(w,recipient,&owner,None));
                }
            }
            Intent::Remove(key,name)=>{
                let name=crate::native_methods::migrated_3c7916bf69c321db75e1(&Some(name.as_str()))?;
                let index=locate(key)?;
                let h=&mut claims.list[index];
                let target=*h.members.iter().find(|&&id|account(w,id)==name)?;
                if who!=h.owner && who!=target {return None}
                h.remove_member(target);
                out.frames.push(h.sync(w));
            }
            Intent::Owner(key,name)=>{
                let name=crate::native_methods::migrated_3c7916bf69c321db75e1(&Some(name.as_str()))?;
                let index=locate(key)?;
                let (target,_)=self.safehouse_player(name)?;
                if who!=claims.list[index].owner || target==who || !self.can_claim(target)
                    || claims.channel(target).is_some_and(|ch|ch!=claims.list[index].channel) {return None}
                claims.forget_invites(target);
                let h=&mut claims.list[index];
                h.transfer(target);
                if h.members.len()>=i16::MAX as usize {return None}
                out.frames.push(h.sync(w));
            }
            Intent::Respawn(key,name,on)=>{
                let name=crate::native_methods::migrated_3c7916bf69c321db75e1(&Some(name.as_str()))?;
                let index=locate(key)?;
                let h=&mut claims.list[index];
                if !h.member(who) || account(w,who)!=name || on && !w.pack.assets.settings.safehouse_respawn {
                    return None
                }
                h.set_respawn(who,on);
                out.frames.push(h.sync(w));
            }
            Intent::Title(key,title)=>{
                let index=locate(key)?;
                let h=&mut claims.list[index];
                if h.owner!=who {return None}
                h.title=title;
                out.frames.push(h.sync(w));
            }
            Intent::Release(key)=>{
                let index=locate(key)?;
                if claims.list[index].owner!=who {return None}
                out.frames.push(claims.list.remove(index).release());
            }
        }
        Some(out)
    }
    pub(super) fn console_house(&mut self,args:&[&str])->io::Result<bool> {
        let [_,title,..]=args else {return Ok(false)};
        let mut claims=self.world.safehouses.claims.clone();
        let Some(i)=claims.list.iter().position(|h|h.title==*title) else {return Ok(false)};
        let w=&self.world;
        let (only,frame)=match args {
            ["addtosafehouse",_,guest]=>{
                let Some((id,dest))=self.safehouse_player(guest) else {return Ok(false)};
                if claims.channel(id).is_some() {return Ok(false)}
                let h=&mut claims.list[i];
                if h.members.len()+2>i16::MAX as usize {return Ok(false)}
                h.pending.insert(id,(None,dest));
                (Some(dest),h.invite(w,id,"admin",None))
            }
            ["kickfromsafehouse",_,member]=>{
                let h=&mut claims.list[i];
                let Some(&id)=h.members.iter().find(|&&id|account(w,id)==*member) else {
                    return Ok(false)
                };
                h.remove_member(id);
                (None,h.sync(w))
            }
            ["releasesafehouse",_]=> (None,claims.list.remove(i).release()),
            _=>return Ok(false),
        };
        self.publish_houses(claims,Publication{only,frames:vec![frame]})
    }
    fn publish_houses(&mut self,mut claims:Claims,mut publication:Publication)->io::Result<bool> {
        // A released or transferred house cannot carry a negotiation
        // into a new claim. A new member cannot remain its challenger.
        for old in self.world.safehouses.claims.list.iter().filter(|h|!h.wars.is_empty()) {
            let current=claims.list.iter_mut().find(|h|h.channel==old.channel);
            if let Some(h)=current {
                let owner=h.owner;
                let members=&h.members;
                h.wars.retain(|v|owner==old.owner && owner!=v.attacker && !members.contains(&v.attacker));
            }
            let after=claims.list.iter().find(|h|h.channel==old.channel);
            for v in &old.wars {
                if after.is_none_or(|h|!h.wars.iter().any(|n|n.attacker==v.attacker)) {
                    publication.frames.push(v.ended().frame(old.area,&self.world));
                }
            }
        }
        let image=claims.encode(&self.world);
        if image.len()>1_048_576 || publication.frames.iter().any(|frame|frame.len()>65_535) {
            return Ok(false)
        }
        let book=&mut self.world.safehouses;
        book.checkpoint.save(self.world.app.store(),image)?;
        book.dirty=true;
        let old=std::mem::replace(&mut book.claims,claims);
        for peer in &mut self.live {
            let Some(id)=peer.active() else {continue};
            if publication.only.is_none_or(|link|link==peer.link) {
                for packet in &publication.frames {peer.send_to_connection(packet.clone());}
            }
            if self.world.pack.assets.settings.streams&64!=0 {
                let was=old.channel(id.owner);
                let now=book.channel(id.owner);
                if was!=now {
                    if let Some(ch)=was {peer.notify(channel_packet(ch,false));}
                    if let Some(ch)=now {peer.notify(channel_packet(ch,true));}
                }
            }
        }
        self.refresh_map_groups();
        Ok(true)
    }
    fn plan_war(&self,who:OwnerId,claims:&mut Claims,request:WarRequest,now:u64)->Option<Vec<u8>> {
        let w=&self.world;
        let rules=&w.pack.assets.settings;
        if !rules.war || !self.survival.summary(who).is_some_and(|(_,hp)|hp>0.) {return None}
        let index=claims.list.iter().position(|h|h.area.id()==request.house)?;
        if request.next==WarState::Claimed {
            if request.attacker!=account(w,who) || claims.list.iter().any(|h|
                h.wars.iter().any(|v|v.attacker==who)) {return None}
            let h=&mut claims.list[index];
            if h.member(who) {return None}
            let deadline=now.checked_add(u64::from(rules.war_delay)*1000)?;
            let entry=War{attacker:who,state:WarState::Claimed,deadline};
            h.wars.push(entry);
            return Some(entry.frame(h.area,w))
        }
        let h=&mut claims.list[index];
        let war=h.wars.iter_mut().find(|v|account(w,v.attacker)==request.attacker)?;
        if now>=war.deadline || !request.next.follows(war.state) {return None}
        let responder=match request.next {
            WarState::Canceled=>war.attacker,
            WarState::Accepted|WarState::Refused=>h.owner,
            _=>return None,
        };
        if who!=responder {return None}
        // A reply cannot pull the start time forward or restart the delay.
        war.state=request.next;
        Some(war.frame(h.area,w))
    }
    pub(super) fn war_request(&mut self,i:usize,b:&[u8],ms:u64)->io::Result<bool> {
        if b.len()>42 {return Ok(false)}
        let peer=&mut self.live[i];
        let Some((actor,_))=peer.inventory_actor(&self.world.app) else {return Ok(false)};
        if peer.house_until>ms.saturating_add(2000) {return Ok(true)}
        peer.house_until=peer.house_until.max(ms).saturating_add(500);
        let Some(request)=WarRequest::read(b) else {return Ok(false)};
        let mut claims=self.world.safehouses.claims.clone();
        let Some(frame)=self.plan_war(actor.owner,&mut claims,request,ms) else {return Ok(true)};
        self.publish_houses(claims,Publication{only:None,frames:vec![frame]})?;
        Ok(true)
    }
    fn advance_wars(&mut self,ms:u64)->io::Result<()> {
        let w=&self.world;
        let rules=&w.pack.assets.settings;
        if !w.safehouses.claims.list.iter().any(|h|
            h.wars.iter().any(|v|!rules.war || ms>=v.deadline)) {return Ok(())}
        let mut claims=w.safehouses.claims.clone();
        let mut frames=Vec::new();
        for idx in (0..claims.list.len()).rev() {
            let h=&mut claims.list[idx];
            let mut release=false;
            let mut changed=false;
            for mut war in std::mem::take(&mut h.wars) {
                if !rules.war || release {continue}
                if ms<war.deadline {h.wars.push(war); continue}
                match war.state {
                    WarState::Accepted|WarState::Canceled=>{
                        war.deadline=ms.saturating_add(u64::from(rules.war_duration)*1000);
                        war.state=if war.state==WarState::Accepted {WarState::Started} else {WarState::Blocked};
                        frames.push(war.frame(h.area,w));
                        h.wars.push(war);
                    }
                    WarState::Refused|WarState::Claimed=>{
                        h.points=h.points.saturating_add(1);
                        changed=true;
                        release=rules.war_points>0 && h.points as u32>=rules.war_points;
                    }
                    WarState::Started|WarState::Blocked|WarState::Ended=>{}
                }
            }
            if release {frames.push(claims.list.remove(idx).release());}
            else if changed {frames.push(h.sync(w));}
        }
        // The same durable update publishes score changes, lost membership
        // and the corresponding end notices together.
        self.publish_houses(claims,Publication{only:None,frames})?;
        Ok(())
    }
    pub(super) fn safehouse_packet(&mut self,i:usize,ordinal:u16,b:&[u8],ms:u64)->io::Result<bool> {
        if b.len()>528 || self.live[i].active().is_none() {return Ok(false)}
        let peer=&mut self.live[i];
        if peer.house_until>ms.saturating_add(2000) {return Ok(true)}
        peer.house_until=peer.house_until.max(ms).saturating_add(500);
        let Some(request)=Intent::parse(peer,ordinal,b) else {return Ok(false)};
        let mut staged=self.world.safehouses.claims.clone();
        let Some(out)=self.plan_house(&self.live[i],&mut staged,request,wall_ms()?) else {return Ok(true)};
        self.publish_houses(staged,out)?;
        Ok(true)
    }
    pub(super) fn safehouse_entry(&mut self,i:usize) {
        let Some(id)=self.live[i].active() else {return};
        self.world.safehouses.connected.insert(id.owner,self.live[i].link);
        self.world.safehouses.dirty=true;
        for h in &self.world.safehouses.claims.list {
            self.live[i].notify(h.sync(&self.world));
            for entry in &h.wars {self.live[i].notify(entry.frame(h.area,&self.world));}
            if h.member(id.owner) && self.world.pack.assets.settings.streams&64!=0 {
                self.live[i].notify(channel_packet(h.channel,true));
            }
        }
    }
    pub(super) fn advance_safehouses(&mut self,ms:u64)->io::Result<()> {
        self.world.safehouses.clock_ms=ms;
        self.advance_wars(ms)?;
        let removal=u64::from(self.world.pack.assets.settings.safehouse_removal)*3_600_000;
        let book=&mut self.world.safehouses;
        if book.claims.list.is_empty() || ms<book.next_poll {return Ok(())}
        book.next_poll=ms.saturating_add(1000);
        let now=wall_ms()?;
        let mut next=None;
        let mut released=Vec::new();
        for (index,h) in self.world.safehouses.claims.list.iter().enumerate().rev() {
            let expired=removal>0 && now>h.visited.saturating_add(removal);
            if !expired && now.saturating_sub(h.visited)<60_000 {continue}
            let occupied=self.live.iter().filter_map(|p|self.world.viewer(p))
                .any(|(id,pos,_)|h.member(id.owner) && h.area.contains(pos.tile()));
            if !expired && !occupied {continue}
            let staged=next.get_or_insert_with(||self.world.safehouses.claims.clone());
            if occupied {staged.list[index].visited=now}
            else {released.push(staged.list.remove(index).release())}
        }
        if let Some(claims)=next {
            self.publish_houses(claims,Publication{only:None,frames:released})?;
        }
        Ok(())
    }
}
