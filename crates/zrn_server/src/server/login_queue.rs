//! Packet 2 is sent after the profile exchange. Authentication has already
//! reserved a unique slot. A queue turn only authorizes map loading.
use super::{Connection,Host,Peer,Phase};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct LoadingQueue {
    waiting:VecDeque<Connection>,
    current:Option<(Connection,u64)>,
    update_at:u64,
    refresh_at:u64,
}
impl LoadingQueue {
    fn has_turn(&self,link:Connection)->bool {
        self.current.is_some_and(|(owner,_)|owner==link)
    }
    fn contains(&self,link:Connection)->bool {
        self.has_turn(link) || self.waiting.contains(&link)
    }
    fn drop_link(&mut self,link:Connection)->bool {
        if self.has_turn(link) {self.current=None;return true}
        if let Some(at)=self.waiting.iter().position(|x|*x==link) {
            self.waiting.remove(at);
            return true
        }
        false
    }
}
fn ready(p:&Peer)->bool {
    p.id.is_some() && p.slots&1!=0 && matches!(p.phase,Phase::Lobby) && !p.overflow
}
fn allow_loading(p:&mut Peer) {
    p.phase=Phase::Loading;
    p.notify(vec![0x86,0,2,1]);
}
impl Host<'_> {
    fn loading_count(&self)->usize {
        self.live.iter().filter(|p|p.id.is_some() &&
            matches!(p.phase,Phase::Loading|Phase::Active{..})).count()
    }
    fn queue_information(&self)->Vec<u8> {
        let mut fields=Vec::with_capacity(68);
        let clock=&self.world.clock;
        fields.extend((self.world.pack.assets.settings.capacity as u16).to_be_bytes());
        fields.extend((self.loading_count() as u16).to_be_bytes());
        fields.extend((self.population.occupied_tiles().count() as u32).to_be_bytes());
        // No native cause-specific daily kill or burn events are recorded
        // yet. Never populate these counters from a client statistic.
        fields.extend([0u8;7*4]);
        fields.extend(clock.queue_date());
        let value=|key:&str|self.climate.script.iter()
            .find_map(|&(k,v)|(k==key).then_some(v)).unwrap_or(0.);
        for x in [value("BaseTemperature"),value("Humidity"),value("PrecipitationIntensity"),
            value("WindPower")*120.,value("WindAngleDegrees"),value("FogIntensity")] {
            fields.extend(x.to_be_bytes());
        }
        let season=self.climate.seasons().and_then(|s|s.at_day(clock.civil_day()));
        fields.push(season.map_or(0,|s|s.period as u8));
        fields.push(value("MoonPhase") as u8);
        fields
    }
    fn queue_positions(&mut self,ms:u64) {
        self.loading.refresh_at=ms.saturating_add(20_000);
        if self.loading.waiting.is_empty() {return}
        let fields=self.queue_information();
        for (n,&link) in self.loading.waiting.iter().enumerate() {
            if let Some(p)=self.live.iter_mut().find(|p|p.link==link && ready(p)) {
                let mut packet=vec![0x86,0,2,2,(n+1) as u8];
                packet.extend_from_slice(&fields);
                p.notify(packet);
            }
        }
    }
    fn next_loader(&mut self,ms:u64) {
        if self.loading.current.is_some() || self.loading.waiting.is_empty() {return}
        let rules=&self.world.pack.assets.settings;
        if self.loading_count()>=rules.capacity {return}
        while let Some(link)=self.loading.waiting.pop_front() {
            let Some(p)=self.live.iter_mut().find(|p|p.link==link && ready(p)) else {continue};
            allow_loading(p);
            let deadline=ms.saturating_add(u64::from(rules.loading_timeout)*1000);
            self.loading.current=Some((link,deadline));
            break
        }
    }
    pub(super) fn request_loading(&mut self,i:usize,ms:u64)->bool {
        let p=&mut self.live[i];
        if !ready(p) {return false}
        if !self.world.pack.assets.settings.login_queue {
            allow_loading(p);
            return true
        }
        if self.loading.contains(p.link) {return true}
        self.loading.waiting.push_back(p.link);
        self.next_loader(ms);
        self.queue_positions(ms);
        true
    }
    pub(super) fn finish_loading(&mut self,i:usize,ms:u64)->bool {
        let p=&mut self.live[i];
        if p.id.is_none() || p.done || !matches!(p.phase,Phase::Loading) {return false}
        if self.world.pack.assets.settings.login_queue
            && !self.loading.current.is_some_and(|(link, until)| link == p.link && ms < until) {
            let link = p.link;
            p.refuse(ms);
            self.forget_loader(link, ms);
            return false;
        }
        // The peer's eight-byte load time is informational. Only the host
        // clock may expire a turn. A late completion cannot expire a successor.
        p.done=true;
        p.notify(vec![0x86,0,3,0,0,0,0,0,0,0,0]);
        let link=p.link;
        self.forget_loader(link,ms);
        true
    }
    pub(super) fn forget_loader(&mut self,link:Connection,ms:u64) {
        if self.loading.drop_link(link) {
            self.next_loader(ms);
            self.queue_positions(ms);
        }
    }
    pub(super) fn advance_loading(&mut self,ms:u64) {
        for i in 0..self.live.len() {
            if self.live[i].lobby_data.expired(ms) {
                let link=self.live[i].link;
                self.release(i);
                self.live[i].refuse(ms);
                self.forget_loader(link,ms);
            }
        }
        if !self.world.pack.assets.settings.login_queue {return}
        if ms>=self.loading.update_at {
            self.loading.update_at=ms.saturating_add(3050);
            let old=self.loading.waiting.len();
            self.loading.waiting.retain(|link|self.live.iter().any(|p|p.link==*link && ready(p)));
            if let Some((link,until))=self.loading.current
                && (ms>=until || !self.live.iter().any(|p|p.link==link && p.id.is_some()
                    && matches!(p.phase,Phase::Loading) && !p.done)) {
                if ms >= until {
                    if let Some(p) = self.live.iter_mut().find(|p| p.link == link
                        && matches!(p.phase, Phase::Loading) && !p.done) {
                        // Expiring the queue lease must also revoke the old
                        // peer's permission to complete loading.
                        p.refuse(ms);
                    }
                }
                self.loading.current=None;
            }
            self.next_loader(ms);
            if old!=self.loading.waiting.len() {self.queue_positions(ms)}
        }
        if ms>=self.loading.refresh_at {self.queue_positions(ms)}
    }
}
