//! Stock ChatServer routing for the default public tab. Whispers have a
//! non-recycled chat ID and exactly two generation-bound memberships.
use super::*;
use stock::{int, text, utf};

#[derive(Default)]
pub(super) struct Chats {
    next: u32,
    whispers: HashMap<u32, [Connection; 2]>,
}
#[derive(Default)]
pub(super) struct Rate {
    until: u64,
}
#[derive(Default)]
pub(super) struct Signals {
    color:Option<[u8;12]>,
    color_until:u64,
    perks_until:u64,
    splash_until:u64,
}
fn color_frame(id:Identity,rgb:[u8;12])->Vec<u8> {
    let mut out=network_frame::PacketKind::ChangeTextColor.start_packet();
    out.extend(id.online().to_be_bytes());
    out.extend(rgb);
    out
}
impl Rate {
    fn allow(&mut self, ms: u64) -> bool {
        // Five immediate messages, then one token every 750ms. Charge
        // failed destinations and unknown chats as well as broadcasts.
        if self.until > ms.saturating_add(3000) {
            return false;
        }
        self.until = self.until.max(ms).saturating_add(750);
        true
    }
}
pub(super) fn server_notice(author:Option<&str>,line:&str,alert:bool)->Option<Vec<u8>> {
    let who=author.unwrap_or("Server");
    if who.trim().is_empty() || who.len()>32 || who.chars().any(char::is_control)
        || line.trim().is_empty() || line.len()>2048 || line.chars().any(char::is_control)
    {return None}
    let mut out=message(5,who.as_bytes(),line.as_bytes());
    let flags=out.len()-2;
    out[flags]=u8::from(alert);
    out[flags+1]=u8::from(author.is_none());
    Some(out)
}
fn message(id: u32, author: &[u8], body: &[u8]) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::ChatMessageToPlayer.start_packet();
    f.extend(id.to_be_bytes());
    utf(&mut f, author);
    utf(&mut f, body);
    match id {
        0 => f.push(0),
        5 => f.extend([0, 1]),
        _ => (),
    }
    f
}
fn string<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a str> {
    let s = std::str::from_utf8(text(input, n)?).ok()?;
    (!s.trim().is_empty() && !s.chars().any(char::is_control)).then_some(s)
}
fn join(id: u32, a: &str, b: &str) -> Vec<u8> {
    let mut f = crate::server::network_frame::PacketKind::PlayerJoinChat.start_packet();
    f.extend(1u32.to_be_bytes()); // ChatType.whisper
    f.extend(0u16.to_be_bytes()); // main tab
    f.extend(id.to_be_bytes());
    f.push(0); // default WhisperChat settings
    utf(&mut f, a.as_bytes());
    utf(&mut f, b.as_bytes());
    f
}
impl Host<'_> {
    pub(super) fn console_notice(&mut self,text:&str)->bool {
        let line=text.trim();
        let line=line.strip_prefix('"').and_then(|s|s.strip_suffix('"')).unwrap_or(line);
        let Some(frame)=server_notice(None,line,true) else {return false};
        if self.live.iter().any(|p|p.active().is_some() && (p.overflow || p.out.len()>=MAX_NOTIFICATIONS)) {
            return false
        }
        for p in &mut self.live {
            if p.active().is_some() {p.notify(frame.clone())}
        }
        true
    }
    pub(super) fn leave_chats(&mut self, link: Connection) {
        let live = &mut self.live;
        self.chats.whispers.retain(|id, pair| {
            if !pair.contains(&link) {
                return true;
            }
            if let Some(peer) = live
                .iter_mut()
                .find(|p| p.link != link && pair.contains(&p.link) && p.active().is_some())
            {
                let mut f = crate::server::network_frame::PacketKind::PlayerLeaveChat.start_packet();
                f.extend(id.to_be_bytes());
                f.extend(1u32.to_be_bytes());
                peer.notify(f);
            }
            false
        });
    }
    pub(super) fn receive_text_color(&mut self,i:usize,b:&[u8],ms:u64)->bool {
        let [0,0,rgb @ ..]=b else {return false};
        let Ok(bytes)=<[u8;12]>::try_from(rgb) else {return false};
        if bytes.chunks_exact(4).any(|v| !(0.0..=1.0).contains(&f32::from_be_bytes(v.try_into().unwrap()))) {
            return false;
        }
        let Some(id)=self.live[i].active() else {return false};
        let state=&mut self.live[i].signals;
        if state.color==Some(bytes) || ms<state.color_until {return true}
        state.color=Some(bytes);
        state.color_until=ms.saturating_add(250);
        self.broadcast(i,&color_frame(id,bytes));
        true
    }

    // ConnectedPlayer carries the original color. Replay a later change
    // right after that frame, including when a peer rebuilds a missing actor.
    pub(super) fn replay_text_color(&mut self,recipient:usize,id:Identity) {
        let color=self.live.iter().find_map(|p| {
            let other=p.active()?;
            if other.owner==id.owner && other.slot==id.slot {p.signals.color} else {None}
        });
        if let Some(rgb)=color {self.live[recipient].notify(color_frame(id,rgb))}
    }

    pub(super) fn receive_perk_levels(&mut self,i:usize,b:&[u8],ms:u64)->bool {
        let [0,levels @ ..]=b else {return false};
        if levels.len()!=12 {return false}
        let Some(id)=self.live[i].active() else {return false};
        if ms<self.live[i].signals.perks_until {return true}
        // The three client integers are an update request only. The saved
        // profile owns Sneak, Strength and Fitness, even after a reconnect.
        let Some(frame)=self.survival.perks(id) else {return false};
        self.live[i].signals.perks_until=ms.saturating_add(750);
        self.broadcast(i,&frame);
        true
    }

    pub(super) fn receive_fish_splash(&mut self,i:usize,b:&[u8],ms:u64)->bool {
        if b.len()!=16 {return false}
        let Some((_,source,width))=self.world.viewer(&self.live[i]) else {return false};
        let x=i32::from_be_bytes(b[..4].try_into().unwrap());
        let y=i32::from_be_bytes(b[4..8].try_into().unwrap());
        let Ok(tile)=position((x,y,0)) else {return false};
        let coord=(x.div_euclid(8),y.div_euclid(8));
        if b[8..].chunks_exact(4).any(|v| {
            let offset=f32::from_be_bytes(v.try_into().unwrap());
            !offset.is_finite() || offset.abs()>1.0
        }) {return false}
        let peer=&self.live[i];
        if ms<peer.signals.splash_until || !source.relevant(tile,width)
            || !peer.downloads.received_chunk(coord) || peer.downloads.refreshing(coord) {return true}
        self.live[i].signals.splash_until=ms.saturating_add(250);
        let mut out=network_frame::PacketKind::StartFishSplash.start_packet();
        out.extend_from_slice(b);
        for (j,target) in self.live.iter_mut().enumerate() {
            if j!=i && let Some((_,viewer,range))=self.world.viewer(target)
                && viewer.relevant(tile,range) && target.downloads.received_chunk(coord)
                && !target.downloads.refreshing(coord) && target.out.len()<MAX_NOTIFICATIONS/2
            {
                target.notify(out.clone());
            }
        }
        true
    }
    pub(super) fn death_notice(&mut self, index: usize, owner: OwnerId) {
        if self.world.pack.assets.settings.announce_death {
            let name = &self.world.records[&owner].account.name;
            let f = message(5, b"Server", format!("{name} has died.").as_bytes());
            self.broadcast(index, &f);
        }
    }
    pub(super) fn chat(&mut self, i: usize, kind: u8, mut b: &[u8], ms: u64) -> bool {
        let Some((id, source, _)) = self.world.viewer(&self.live[i]) else {
            return false;
        };
        if b.len() > 2090 {
            return false;
        }
        let settings = &self.world.pack.assets.settings;
        let channel = if kind == 16 {
            let Some(id) = int(&mut b) else {
                return false;
            };
            id
        } else {
            0
        };
        let (Some(author), Some(content)) = (
            string(&mut b, 32),
            string(&mut b, if kind == 18 { 32 } else { 2048 }),
        ) else {
            return false;
        };
        let account = &self.world.records[&id.owner].account.name;
        if !account.eq_ignore_ascii_case(author) || !self.live[i].chat_rate.allow(ms) {
            return true;
        }
        let sender = self.live[i].link;
        if kind == 18 {
            if !b.is_empty() {
                return false;
            }
            let recipient = self.live.iter().enumerate().find_map(|(j, p)| {
                let other = p.active()?;
                let name = &self.world.records[&other.owner].account.name;
                (j != i && name.eq_ignore_ascii_case(content) && settings.streams & 8 != 0)
                    .then_some((j, p.link, name))
            });
            let Some((j, other, name)) = recipient else {
                let mut f = crate::server::network_frame::PacketKind::PlayerNotFound.start_packet();
                utf(&mut f, content.as_bytes());
                self.live[i].notify(f);
                return true;
            };
            if self
                .chats
                .whispers
                .values()
                .any(|pair| pair.contains(&sender) && pair.contains(&other))
            {
                return true;
            }
            let Some(next) = self
                .chats
                .next
                .max(5)
                .checked_add(1)
                .filter(|v| *v < safehouses::CHANNEL_BASE)
            else {
                return false;
            };
            self.chats.next = next;
            self.chats.whispers.insert(next, [sender, other]);
            let f = join(next, account, name);
            for k in [i, j] {
                self.live[k].notify(f.clone());
                self.live[k].notify(vec![134, 1, 19, 0, 0]);
            }
            return true;
        }
        // No client may claim server authorship, a relay flag or radio
        // provenance. Radio has a separate device-dependent payload.
        if (safehouses::CHANNEL_BASE..factions::CHANNEL_BASE).contains(&channel) {
            let book=&self.world.safehouses;
            if b.is_empty() && settings.streams&64!=0 && book.channel(id.owner)==Some(channel) {
                let frame=message(channel,account.as_bytes(),content.as_bytes());
                for peer in &mut self.live {
                    if peer.active().is_some_and(|p|book.channel(p.owner)==Some(channel)) {
                        peer.notify(frame.clone());
                    }
                }
            }
            return true;
        }
        if channel>=factions::CHANNEL_BASE {
            if b.is_empty() && settings.faction && settings.streams&32!=0
                && self.factions.channel(id.owner)==Some(channel) {
                let frame=message(channel,account.as_bytes(),content.as_bytes());
                for peer in &mut self.live {
                    if peer.active().is_some_and(|p|self.factions.channel(p.owner)==Some(channel)) {
                        peer.notify(frame.clone());
                    }
                }
            }
            return true;
        }
        let target = match channel {
            0 if b == [0] && settings.global && settings.streams & 1 != 0 => None,
            1 if b.is_empty() && settings.streams & 2 != 0 => None,
            2 if b.is_empty() && settings.streams & 4 != 0 => None,
            6.. if b.is_empty() && settings.streams & 8 != 0 => {
                let Some(pair) = self
                    .chats
                    .whispers
                    .get(&channel)
                    .filter(|pair| pair.contains(&sender))
                else {
                    return true;
                };
                Some(if pair[0] == sender { pair[1] } else { pair[0] })
            }
            _ => return true,
        };
        let f = message(channel, account.as_bytes(), content.as_bytes());
        if matches!(channel, 1 | 2) {
            let audible = if channel == 1 { 30 } else { 60 };
            self.live[i].speech = wave::Speech::begin(self, i, content, ms, audible);
        }
        for peer in &mut self.live {
            if peer.link == sender || target.is_some_and(|to| peer.link != to) {
                continue;
            }
            let Some((_, pos, _)) = self.world.viewer(peer) else {
                continue;
            };
            if matches!(channel, 1 | 2) {
                let dx = i64::from(source.x) - i64::from(pos.x);
                let dy = i64::from(source.y) - i64::from(pos.y);
                let range = if channel == 1 { 30 } else { 60 };
                if dx * dx + dy * dy >= range * range {
                    continue;
                }
            }
            peer.notify(f.clone());
        }
        true
    }
}
