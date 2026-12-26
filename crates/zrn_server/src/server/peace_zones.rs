use super::{Host,Peer,MAX_NOTIFICATIONS,stock,network_frame::PacketKind};
use crate::persistence::runtime::Snapshot;
use std::{io,collections::{HashMap,VecDeque},sync::Arc};

const LIMIT:usize=4096;
#[derive(PartialEq,Eq)]
struct Zone { title:String, bounds:[i32;4], size:i32 }
impl Zone {
    fn rectangle(title:&str,[a,b,c,d]:[i32;4])->Option<Self> {
        if title.trim().is_empty() || title.len()>256 || title.chars().any(char::is_control) {return None}
        let (x,y,right,bottom)=(a.min(c),b.min(d),a.max(c),b.max(d));
        if x==right || y==bottom {return None}
        let size=right.checked_sub(x)?.checked_add(bottom.checked_sub(y)?)?;
        Some(Self{title:title.to_owned(),bounds:[x,y,right,bottom],size})
    }
    fn encode_zone(&self,out:&mut Vec<u8>) {
        for v in self.bounds {out.extend(v.to_be_bytes())}
        out.extend(self.size.to_be_bytes());
        stock::utf(out,self.title.as_bytes());
    }
    fn read_zone(b:&mut &[u8])->Option<Self> {
        let mut coords=[0;4];
        for v in &mut coords {*v=stock::int(b)? as i32;}
        let size=stock::int(b)? as i32;
        let title=std::str::from_utf8(stock::text(b,256)?).ok()?;
        let result=Self::rectangle(title,coords)?;
        (result.bounds==coords && result.size==size).then_some(result)
    }
    fn zone_frame(&self,remove:bool)->Vec<u8> {
        let mut out=PacketKind::SyncNonPvpZone.start_packet();
        self.encode_zone(&mut out);
        out.push(u8::from(remove));
        out
    }
}
#[derive(Clone,Default)]
struct Zones {
    entries:Vec<Arc<Zone>>,
    named:HashMap<String,Arc<Zone>>,
}
impl Zones {
    fn add_zone(&mut self,zone:Zone)->bool {
        if self.entries.len()>=LIMIT || self.named.contains_key(&zone.title) {return false}
        let row=Arc::new(zone);
        self.named.insert(row.title.clone(),row.clone());
        self.entries.push(row);
        true
    }
    fn restore_zones(mut b:&[u8])->Option<Self> {
        let mut next=Self::default();
        if b.is_empty() {return Some(next)}
        b=b.strip_prefix(b"NP01")?;
        let count=stock::int(&mut b)? as usize;
        if count>LIMIT {return None}
        for _ in 0..count {
            if !next.add_zone(Zone::read_zone(&mut b)?) {return None}
        }
        b.is_empty().then_some(next)
    }
    fn encode_zones(&self)->Vec<u8> {
        let mut b=b"NP01".to_vec();
        b.extend((self.entries.len() as u32).to_be_bytes());
        for zone in &self.entries {zone.encode_zone(&mut b)}
        b
    }
}
pub(super) struct Book {
    checkpoint:Snapshot,
    zones:Arc<Zones>,
    pub(super) dirty:bool,
}
impl Book {
    pub(super) fn open(app:&super::Application)->io::Result<Self> {
        let checkpoint=Snapshot::open(app.store(),"nonpvp-v1".to_owned())?;
        let zones=Zones::restore_zones(checkpoint.image())
            .ok_or_else(||io::Error::other("invalid non-PvP zone image"))?;
        Ok(Self{checkpoint,zones:Arc::new(zones),dirty:false})
    }
    pub(super) fn contains(&self, tile: (i32, i32, i32)) -> bool {
        self.zones.entries.iter().any(|z| {
            tile.0 >= z.bounds[0] && tile.0 < z.bounds[2]
                && tile.1 >= z.bounds[1] && tile.1 < z.bounds[3]
        })
    }
    pub(super) fn project_zones(&self,lua:&mlua::Lua,api:&mlua::Table)->mlua::Result<()> {
        let list=lua.create_table()?;
        for (i,row) in self.zones.entries.iter().enumerate() {
            let values=lua.create_sequence_from(row.bounds)?;
            values.raw_set("title",row.title.as_str())?;
            list.raw_set(i+1,values)?;
        }
        api.raw_get::<mlua::Function>("projectPeaceZones")?.call::<()>(list)
    }
}

// An accepted frame persists in the ordered queue. If the catalog
// changes mid-transfer, diff against queued rows, including removals.
#[derive(Default)]
pub(super) struct Delivery {
    target:Option<Arc<Zones>>,
    queued:HashMap<String,Arc<Zone>>,
    pending:VecDeque<(Arc<Zone>,bool)>,
}
fn send_changes(peer:&mut Peer,zones:&Arc<Zones>) {
    if peer.active().is_none() || peer.overflow {return}
    let send=&mut peer.peace_zones;
    if !send.target.as_ref().is_some_and(|v|Arc::ptr_eq(v,zones)) {
        send.pending.clear();
        for (name,old) in &send.queued {
            if zones.named.get(name)!=Some(old) {send.pending.push_back((old.clone(),true))}
        }
        for item in &zones.entries {
            if send.queued.get(&item.title)!=Some(item) {send.pending.push_back((item.clone(),false))}
        }
        send.target=Some(zones.clone());
    }
    for _ in 0..8 {
        if peer.out.len()>=MAX_NOTIFICATIONS/2 {break}
        let Some((zone,remove))=peer.peace_zones.pending.pop_front() else {break};
        peer.notify(zone.zone_frame(remove));
        if remove {peer.peace_zones.queued.remove(&zone.title);}
        else {peer.peace_zones.queued.insert(zone.title.clone(),zone);}
    }
}
impl Host<'_> {
    pub(super) fn send_zone_changes(&mut self) {
        for peer in &mut self.live {send_changes(peer,&self.world.peace_zones.zones)}
    }
    pub(super) fn console_zone(&mut self,args:&[&str])->io::Result<bool> {
        let mut next=(*self.world.peace_zones.zones).clone();
        match args {
            ["nonpvp"]=>{
                for z in &next.entries {eprintln!("nonpvp {:?} {:?}",z.title,z.bounds)}
                return Ok(true)
            }
            ["nonpvp-add",title,coords @ ..] if coords.len()==4=>{
                let mut bounds=[0;4];
                for (v,s) in bounds.iter_mut().zip(coords) {
                    let Ok(n)=s.parse() else {return Ok(false)};
                    *v=n;
                }
                let Some(zone)=Zone::rectangle(title,bounds) else {return Ok(false)};
                if !next.add_zone(zone) {return Ok(false)}
            }
            ["nonpvp-remove",title]=>{
                if next.named.remove(*title).is_none() {return Ok(false)}
                next.entries.retain(|item|item.title!=*title);
            }
            _=>return Ok(false),
        }
        let image=next.encode_zones();
        if image.len()>1_048_576 {return Ok(false)}
        let book=&mut self.world.peace_zones;
        book.checkpoint.save(self.world.app.store(),image)?;
        book.zones=Arc::new(next);
        book.dirty=true;
        self.send_zone_changes();
        Ok(true)
    }
}
