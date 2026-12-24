use super::*;

#[derive(Clone,Copy)]
struct Subject {
    link:Connection,
    generation:u64,
    online:i16,
}

#[derive(Default)]
pub(super) struct View {
    details:Vec<Subject>,
    request_after:u64,
    positions_after:u64,
}
pub(super) struct Message {
    pub(super) frame:Vec<u8>,
    details:bool,
}
impl View {
    pub(super) fn sent(&mut self,packet:Message,ms:u64) {
        if packet.details {self.details.clear()}
        else {self.positions_after=ms.saturating_add(1000)}
    }
}

fn subject(w:&WorldHost<'_>,p:&Peer)->Option<Subject> {
    let Phase::Active{admission,..}=p.phase else {return None};
    Some(Subject{link:p.link,generation:w.app.admission_generation(&admission)?,online:p.active()?.online()})
}

fn sharing(host:&Host<'_>,a:Identity,b:Identity)->bool {
    let group=|x:Option<u32>,y:Option<u32>| x.is_some() && x==y;
    group(host.factions.channel(a.owner),host.factions.channel(b.owner))
        || group(host.world.safehouses.channel(a.owner),host.world.safehouses.channel(b.owner))
}

fn allowed(host:&Host<'_>,viewer:&Peer,target:&Peer)->Option<(Identity,Position)> {
    let w=&host.world;
    let level=w.pack.assets.settings.remote_positions;
    if level==1 || viewer.link==target.link || target.overflow {return None}
    let (a,from,width)=w.viewer(viewer)?;
    let (b,to,_)=w.viewer(target)?;
    if !host.survival.summary(b.owner).is_some_and(|(_,hp)|hp>0.) {return None}
    if level==4 || sharing(host,a,b) {return Some((b,to))}
    if level!=3 || !from.relevant(to,width) {return None}
    let (x,y,z)=to.tile();
    let (u,v,wz)=from.tile();
    if z!=wz || !viewer.downloads.ground_visible((x.div_euclid(8),y.div_euclid(8))) {return None}
    survival::encounters::visible(host,from.tile(),to.tile(),((u-x) as f32).hypot((v-y) as f32))
        .then_some((b,to))
}

fn write_subject(out:&mut Vec<u8>,w:&WorldHost<'_>,actor:Identity,at:Position,version:u64,full:bool)->Option<()> {
    let account=w.records.get(&actor.owner)?;
    let mut row=Vec::new();
    row.extend(actor.online().to_be_bytes());
    // Within a generation the admitted descriptor, public name and user role are immutable.
    row.extend((version as u16).to_be_bytes());
    if full {
        let (first,last)=starter::profile_names(&account.profile.as_ref()?.body)?;
        for name in [account.account.name.as_str(),first,last,"None"] {stock::utf(&mut row,name.as_bytes())}
        row.extend(1i32.to_be_bytes()); // LoginOnServer
    }
    let [x,y,_]=at.center();
    row.extend(x.to_be_bytes());
    row.extend(y.to_be_bytes());
    if full {row.extend([0,0,0])}
    out.extend(row);
    Some(())
}

impl Host<'_> {
    pub(super) fn map_details(&mut self,i:usize,mut b:&[u8],ms:u64)->bool {
        let Some(count)=b.get(..2).and_then(|s|s.try_into().ok()).map(u16::from_be_bytes) else {return false};
        b=&b[2..];
        if count>64 || b.len()!=usize::from(count)*2 {return false}
        let viewer=&self.live[i];
        if viewer.active().is_none() {return false}
        if self.world.pack.assets.settings.remote_positions==1 || ms<viewer.remote_view.request_after
            || !viewer.remote_view.details.is_empty() {return true}
        let mut requested=Vec::new();
        for id in b.chunks_exact(2) {
            let online=i16::from_be_bytes([id[0],id[1]]);
            if requested.iter().any(|r:&Subject|r.online==online) {continue}
            let Some(target)=self.live.iter().find(|p|p.active().is_some_and(|who|who.online()==online)) else {continue};
            if allowed(self,viewer,target).is_some() && let Some(s)=subject(&self.world,target) {
                requested.push(s);
            }
        }
        self.live[i].remote_view.details=requested;
        self.live[i].remote_view.request_after=ms.saturating_add(200);
        true
    }

    // Retain only request identities during backpressure. Every retry obtains
    // fresh committed membership, climate visibility and coordinates.
    pub(super) fn position_message(&self,link:Connection,ms:u64)->Option<Message> {
        if self.world.pack.assets.settings.remote_positions==1 {return None}
        let viewer=self.live.iter().find(|p|p.link==link)?;
        if viewer.active().is_none() || viewer.downloads.pinned() || !viewer.out.is_empty() {return None}
        let view=&viewer.remote_view;
        let details=!view.details.is_empty();
        if !details && ms<view.positions_after {return None}
        let mut frame=network_frame::PacketKind::WorldMapPlayerPosition.start_packet();
        frame.extend([u8::from(details),0,0]);
        let mut count=0u16;
        for target in &self.live {
            let Some(s)=subject(&self.world,target) else {continue};
            if details && !view.details.iter().any(|p|p.online==s.online && p.generation==s.generation && p.link==s.link) {continue}
            let Some((actor,at))=allowed(self,viewer,target) else {continue};
            if write_subject(&mut frame,&self.world,actor,at,s.generation,details).is_some() {count+=1}
        }
        if count==0 {frame.clear()}
        else {frame[4..6].copy_from_slice(&count.to_be_bytes())}
        Some(Message{frame,details})
    }
}
