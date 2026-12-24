//! Transient equipped CD transport. Only the inserted recording and held
//! item persist. Playback, including a pending stop, ends with admission.
use super::*;

// At normal server speed 1.25 * GameTime's 0.8 bias cancels out. Sixty
// ticks equal one second and the intro/outro counters start at 150.
const SWITCH_MS: u64 = 2500;

pub(in crate::server::inventory::storage) struct Playback {
    link: Connection,
    admission: Admission,
    hand: u8,
    revision: [i64; 3],
    index: i16,
    cursor: usize,
    due: u64,
    headphones: bool,
    stopping: bool,
}

impl Storage {
    pub(in crate::server) fn playing_media(&self, id: i32) -> bool {
        self.playback.get(&id).is_some_and(|s| !s.stopping)
    }
}

fn binding(w: &WorldHost<'_>, who: Identity, id: i32, hand: u8) -> Option<[i64; 3]> {
    let radio = w.storage.materials.get(&id)?;
    let slot = i32::from(hand) - 1;
    let held = materials::held(&w.controls, who.owner);
    let tray = Control(101, id, 0);
    if held.iter().position(|h| *h == Some(id))? != slot as usize
        || w.controls.get(radio.control)? != who.owner.0 as i64
        || w.controls.get(tray)? <= 0
        || w.storage.parents.contains_key(&id)
    {
        return None;
    }
    Some(
        [radio.control, Control(24, who.owner.0 as i32, slot), tray]
            .map(|k| w.controls.revision(k)),
    )
}

fn line_packet(online: i16, s: &Playback) -> Vec<u8> {
    let mut f = vec![134, 1, 39, 0];
    f.extend(online.to_be_bytes());
    f.extend([s.hand, 0, 10]);
    f.extend(s.index.to_be_bytes());
    f.extend((s.cursor as i32).to_be_bytes());
    f
}

impl Host<'_> {
    pub(in crate::server) fn release_media(&mut self, i: usize) {
        let link = self.live[i].link;
        self.live[i].media_until = 0;
        self.world.storage.playback.retain(|_, s| s.link != link);
    }

    pub(super) fn media_request(
        &mut self,
        i: usize,
        hand: u8,
        id: i32,
        radio: &RadioState,
        writable: bool,
        play: bool,
        ms: u64,
    ) {
        let p = &self.live[i];
        let (Some(who), Phase::Active { admission, .. }) = (p.active(), p.phase) else {
            return;
        };
        if self.world.storage.playing_media(id) {
            if !play {
                self.stop_media(i, id, ms);
            }
            return;
        }
        let queued = p
            .out
            .iter()
            .any(|f| matches!(f.as_slice(), [134, 1, 39, ..] | [134, 0, 19, ..]));
        if play
            && writable
            && !queued
            && !p.consolidation.busy()
            && !self.world.storage.playback.contains_key(&id)
            && radio.on
            && let Some(index) = radio.media_index
            && self.world.pack.items.recording_schedule(index).is_some()
            && let Some(revision) = binding(&self.world, who, id, hand)
            && self
                .world
                .selected_radio(who)
                .is_some_and(|(active, _, _)| active == id)
        {
            let s = Playback {
                link: p.link,
                admission,
                hand,
                revision,
                index,
                cursor: 0,
                due: ms.saturating_add(SWITCH_MS),
                headphones: radio.headphones >= 0,
                stopping: false,
            };
            self.world.storage.playback.insert(id, s);
            let start = frame(who.online(), hand, 8, radio);
            if radio.headphones >= 0 {
                self.live[i].notify(start);
            } else {
                self.publish_activation(i, start);
            }
        } else {
            self.live[i].notify(frame(who.online(), hand, 9, radio));
        }
    }

    pub(super) fn stop_media(&mut self, i: usize, id: i32, ms: u64) {
        let p = &self.live[i];
        let Some(who) = p.active() else { return };
        let Some(s) = self.world.storage.playback.get(&id) else {
            return;
        };
        if s.stopping
            || s.link != p.link
            || !matches!(p.phase, Phase::Active { admission, .. } if s.admission == admission)
            || binding(&self.world, who, id, s.hand) != Some(s.revision)
        {
            return;
        }
        let Some((radio, _)) = self.world.personal_radio(who.owner, id) else {
            return;
        };
        let packet = frame(who.online(), s.hand, 9, &radio);
        let Some(s) = self.world.storage.playback.get_mut(&id) else {
            return;
        };
        s.stopping = true;
        s.due = ms.saturating_add(SWITCH_MS);
        if s.headphones {
            self.live[i].notify(packet);
        } else {
            self.publish_activation(i, packet);
        }
    }

    // The stock listener check is a square around the radio's grid square,
    // with a separate exterior/interior check. Use committed positions only.
    fn hear_recording(
        &mut self,
        i: usize,
        headphones: bool,
        guid: &str,
        ms: u64,
    ) -> io::Result<Vec<(usize, Vec<u8>)>> {
        let mut updates = Vec::new();
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else {
            return Ok(updates);
        };
        let source = pos.tile();
        let inside = self.world.power.indoors(source);
        for (j, peer) in self.live.iter_mut().enumerate() {
            if (headphones && i != j) || peer.overflow || peer.out.len() + 2 > MAX_NOTIFICATIONS {
                continue;
            }
            let w = &mut self.world;
            let Some((who, at, _)) = w.viewer(peer) else {
                continue;
            };
            let tile = at.tile();
            if tile.2 != source.2
                || (tile.0 - source.0).abs() > 5
                || (tile.1 - source.1).abs() > 5
                || w.power.indoors(tile) != inside
            {
                continue;
            }
            // Each previously unknown line is recorded even during the
            // 30-multiplier-tick cooldown between applications of BOR.
            let reduce = ms >= peer.media_until;
            let inventory = issued(w, who.owner);
            let held = materials::held(&w.controls, who.owner);
            let profile = w
                .records
                .get_mut(&who.owner)
                .and_then(|r| r.profile.as_mut())
                .ok_or_else(invalid)?;
            let Some((body, publish)) =
                self.survival
                    .prepare_line(who, peer.link, &profile.body, guid, reduce)
            else {
                continue;
            };
            if can_receive(&body, &inventory, held, false).is_none()
                || !w.controls.try_set_with_character(
                    w.app.store(),
                    &[],
                    Some((who.owner, &profile.body, &body)),
                )?
            {
                continue;
            }
            profile.body = body;
            if let Some(frame) = publish(peer) {
                updates.push((j, frame));
            }
            if reduce {
                peer.media_until = ms.saturating_add(625);
            }
        }
        Ok(updates)
    }

    pub(in crate::server) fn advance_media(&mut self, ms: u64) -> io::Result<()> {
        if self.world.storage.playback.is_empty() {
            return Ok(());
        }
        let ids: Vec<_> = self.world.storage.playback.keys().copied().collect();
        for id in ids {
            let s = &self.world.storage.playback[&id];
            let active = self.live.iter().enumerate().find_map(|(i, p)| {
                if p.link != s.link || p.overflow || !p.known_keys.contains(&id)
                    || !matches!(p.phase, Phase::Active { admission, .. } if s.admission == admission)
                {
                    return None;
                }
                let who = p.active()?;
                (binding(&self.world, who, id, s.hand)? == s.revision).then_some((i, who))
            });
            let Some((i, who)) = active else {
                // Never address the previous hand after it has changed owners.
                self.world.storage.playback.remove(&id);
                continue;
            };
            if s.stopping {
                if ms >= s.due {
                    self.world.storage.playback.remove(&id);
                }
                continue;
            }
            let selected = self.world.selected_radio(who);
            if self
                .survival
                .summary(who.owner)
                .is_none_or(|(_, hp)| hp <= 0.)
                || selected.as_ref().is_none_or(|(active, radio, _)| {
                    id != *active
                        || !radio.on
                        || radio.media_index != Some(s.index)
                        || (radio.headphones >= 0) != s.headphones
                })
            {
                self.stop_media(i, id, ms);
                continue;
            }
            if ms < s.due {
                continue;
            }
            let Some((len, guid)) = self
                .world
                .pack
                .items
                .recording_schedule(s.index)
                .and_then(|lines| lines.get(s.cursor))
                .cloned()
            else {
                self.stop_media(i, id, ms);
                continue;
            };
            // An equipped headphone listener's client already advances the
            // local translated lines. Do not duplicate them on the wire.
            let packet = (!s.headphones).then(|| line_packet(who.online(), s));
            let headphones = s.headphones;
            let updates = if selected.is_some_and(|(_, radio, _)| radio.volume > 0.) {
                self.hear_recording(i, headphones, &guid, ms)?
            } else {
                Vec::new()
            };
            // Stock sends at most one line per update. A delayed update
            // restarts its timer without skipping lines or flushing a burst.
            let Some(s) = self.world.storage.playback.get_mut(&id) else {
                continue;
            };
            s.cursor += 1;
            s.due = ms.saturating_add(u64::from(len.clamp(15, 50)) * 100);
            if let Some(packet) = packet {
                self.publish_activation(i, packet);
            }
            // A stock listener can apply the same effect in the client
            // callback. Its authoritative stat projection must follow it.
            for (listener, frame) in updates {
                self.live[listener].notify(frame);
            }
        }
        Ok(())
    }
}
