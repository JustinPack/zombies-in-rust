//! Protocol order is independent from connection ownership. Login only opens
//! the lobby. Neither a content match nor a character form activates a player.
use super::*;
use super::network_frame::PacketOutcome;
use crate::application::Authorization;
use crate::outbox::MovementStatus;
use crate::player::{MovementPolicy, WALK_STEP_MS};
use crate::world::{StepBlock, WALK_CHUNKS, WALK_RADIUS};
use crate::session::PeerAddr;

impl Record {
    /// Only the account's primary local slot has a durable save.
    /// The peer can request a slot but cannot supply the lookup key.
    fn load_network_character(
        &mut self, app: &mut Application, who: Identity, slot: u8,
    ) -> io::Result<Option<(&StockProfile, bool)>> {
        if self.account.owner != who.owner || slot > 3 {
            return Err(io::Error::other("invalid profile binding"));
        }
        if slot != 0 { return Ok(None); }
        let Some(profile) = self.profile.as_mut() else { return Ok(None) };
        if !profile.body.is_empty() {
            let dead = survival::dead(&profile.body)?;
            return Ok(Some((profile, dead)));
        }
        let body = app.wake_stock_player(who.owner, profile.position.tile())?;
        let dead = match survival::dead(&body) {
            Ok(value) => value,
            Err(err) => {
                app.sleep_stock_player(who.owner);
                return Err(err);
            }
        };
        profile.body = body;
        Ok(Some((profile, dead)))
    }
}

impl WorldHost<'_> {
    pub(super) fn handle(&mut self, p: &mut Peer, frame: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = p.id else {
            return Ok(PacketOutcome::Denied);
        };
        let record = self.records.get_mut(&id.owner).expect("verified account");
        let assets = &self.pack.assets;
        let loading = matches!(p.phase, Phase::Loading);
        let active = matches!(p.phase, Phase::Active { .. });
        if !active {
            if let &[0x86, 0, 4, slot @ 0..=3] = frame {
                if p.slots & (1 << slot) != 0 {
                    return Ok(PacketOutcome::Denied);
                }
                let (mut saved, dead) = match record.load_network_character(&mut self.app, id, slot)? {
                    Some((profile, dead)) => (Some(profile.clone()), dead),
                    None => (None, false),
                };
                if let Some(profile) = &mut saved {
                    if let Some(inventory) = &self.inventory {
                        inventory.project(id.owner, &mut profile.body)?;
                    } else {
                        p.known_keys =
                            inventory::project_issued(self, id.owner, &mut profile.body)?;
                    }
                }
                if slot==0 && let Some(choice)=p.respawn {
                    if !dead || !self.respawn_current(id.owner,choice) {return Ok(PacketOutcome::Denied)}
                    if let Some(profile)=&mut saved {profile.position=choice.place}
                }
                let username = &self.records[&id.owner].account.name;
                let reply = if dead {
                    stock::saved_profile(slot, username, saved, true)
                } else {
                    stock::player_profile(slot, username, saved)
                };
                let Some(reply) = reply else {
                    return Ok(PacketOutcome::Denied);
                };
                p.slots |= 1 << slot;
                p.out.push_back(reply);
                return Ok(PacketOutcome::Accepted);
            }
        }
        if p.file == 0
            && matches!(p.phase, Phase::Lobby | Phase::Loading)
            && p.lobby_data.accept_details_reply(frame)
        {
            return Ok(PacketOutcome::Accepted);
        }
        if let Some((kind, id)) = stock::request(frame) {
            if kind == 4 && id <= p.file {
                return Ok(if p.lobby_data.acknowledge(id, &mut p.out, ms) {
                    PacketOutcome::Accepted
                } else {
                    PacketOutcome::Stale
                });
            }
            if (loading || active && id == 5)
                && kind == 1
                && !p.lobby_data.pending()
                && id == p.file + 1
                && (id != 5 || p.checked)
                && match id {
                    4 => self.public_map.lobby(assets, p),
                    5 => self.visits.send_visits(assets, &self.controls, p),
                    _ => assets.lobby_file(id, p),
                }
            {
                p.file = id;
                return Ok(PacketOutcome::Accepted);
            }
            return Ok(PacketOutcome::Denied);
        }
        if loading && p.file == 4 && !p.lobby_data.pending() && !p.checked && assets.checksums_match(frame) {
            let center = match &record.profile {
                Some(profile) => profile.position,
                None => position(PREPARED_SPAWN)?,
            };
            p.downloads.loading(p.respawn.map_or(center,|r|r.place));
            p.checked = true;
            p.out.push_back(stock::CHECKSUM_MATCH.to_vec());
            return Ok(PacketOutcome::Accepted);
        }
        if !p.checked || !(loading || active) {
            return Ok(PacketOutcome::Denied);
        }
        match frame {
            [0x86, 0, 194] => {
                p.extras |= 1;
                return Ok(PacketOutcome::Accepted);
            } // no room overlays in this bake
            [0x86, 1, 38] => {
                p.extras |= 2;
                // A repeated read request must not close a valid session or
                // accumulate identical replies while the sender is blocked.
                if !p.out.iter().any(|f| f.starts_with(&[0x86, 1, 38])) {
                    p.notify(wave::radio_snapshot(assets, &self.clock));
                }
                return Ok(PacketOutcome::Accepted);
            }
            [0x86, 0, 218] => {
                p.extras |= 4;
                if !p.out.iter().any(|f| f.starts_with(&[0x86, 0, 218])) {
                    p.notify(assets.fishing_state());
                }
                return Ok(PacketOutcome::Accepted);
            }
            [0x86, 0, 41, b @ ..] => {
                let Some(refused) = p.downloads.receive(b, &self.map, ms) else {
                    return Ok(PacketOutcome::Malformed);
                };
                // Capacity pressure is retryable, not a malformed request.
                for ids in refused.chunks(240) {
                    let mut reply = crate::server::network_frame::PacketKind::ChunkNotReady.start_packet();
                    reply.extend((ids.len() as u32).to_be_bytes());
                    for id in ids {
                        reply.extend(id.to_be_bytes());
                    }
                    p.notify(reply);
                }
                return Ok(PacketOutcome::Accepted);
            }
            [0x86, 0, 42, b @ ..] => {
                let pinned = p.downloads.pinned();
                if p.downloads.cancel(b).is_none() {
                    return Ok(PacketOutcome::Malformed);
                }
                if pinned && !p.downloads.pinned() {
                    self.reconcile(p);
                }
                return Ok(PacketOutcome::Accepted);
            }
            _ => (),
        }
        if p.downloads.completed == 0 {
            return Ok(PacketOutcome::Stale);
        }
        if let [0x86, 0, 5, body @ ..] = frame {
            if !loading || p.file != 5 || p.lobby_data.pending() || p.created.is_some() {
                return Ok(PacketOutcome::Denied);
            }
            if matches!(record.load_network_character(&mut self.app, id, 0)?, Some((_, false))) {
                return Ok(PacketOutcome::Denied);
            }
            let Some(mut reply) = self.pack.starter.create(body) else {
                return Ok(PacketOutcome::Malformed);
            };
            if !(128..=65536).contains(&(reply.len() - 4)) {
                return Ok(PacketOutcome::Malformed);
            }
            starter::personalize(&mut reply[4..], id)
                .ok_or_else(|| io::Error::other("unsupported stock starter kit"))?;
            let mut issued = reply.split_off(4);
            if survival::dead(&issued)? {
                return Err(io::Error::other("nonliving starter character"));
            }
            // Reuse the same physical inventory and save. The server-selected
            // replacement square is provisional until the admission transaction.
            if let Some(prior) = &record.profile {
                let target=p.respawn.map_or(prior.position,|choice|choice.place);
                for (at, value) in [10, 14, 18].into_iter().zip(target.center()) {
                    issued[at..at + 4].copy_from_slice(&value.to_be_bytes());
                }
            }
            let mut projected = issued.clone();
            if let Some(inventory) = &self.inventory {
                inventory.project(id.owner, &mut projected)?;
            } else {
                p.known_keys = inventory::project_issued(self, id.owner, &mut projected)?;
            }
            p.created = Some(issued);
            reply.extend(projected);
            p.out.push_back(reply);
            return Ok(PacketOutcome::Accepted);
        }
        if record.profile.is_none() && p.created.is_none() {
            return Ok(PacketOutcome::Denied);
        }
        if let [0x86,0,100,payload @ ..]=frame {
            let Some((client,_))=crate::server::network_frame::PacketKind::decode_time_sync(payload)
                else {return Ok(PacketOutcome::Malformed)};
            let reply=crate::server::network_frame::PacketKind::record_time_sync(
                client,ms.saturating_mul(1_000_000) as i64,
            );
            if let Some(f) = p.out.iter_mut().find(|f| f.starts_with(&[0x86, 0, 100])) {
                *f = reply;
            } else if p.out.len() < 32 {
                p.out.push_back(reply);
            }
            return Ok(PacketOutcome::Accepted);
        }
        if !p.done {
            return Ok(PacketOutcome::Denied);
        }
        let pos = match &record.profile {
            Some(profile) => profile.position,
            None => position(PREPARED_SPAWN)?,
        };
        match frame {
            [0x86, 0, 209, 0, b @ ..] => return Ok(PacketOutcome::from_strict(b.len() == 12)),
            [0x86, 0, 134, b @ ..] => return Ok(inventory::container_outcome(b, pos)),
            &[0x86, 0, 6, 0, range, 0] if loading => {
                if record.profile.as_ref().is_some_and(|profile| profile.body.is_empty()) {
                    let _ = record.load_network_character(&mut self.app, id, 0)?;
                }
                let target=p.respawn.map_or(pos,|choice|choice.place);
                return Ok(if self.enter(p, target, range, ms)? {
                    PacketOutcome::Accepted
                } else {
                    PacketOutcome::Denied
                })
            }
            _ => (),
        }
        let Phase::Active {
            admission,
            range,
            movement_clock,
        } = &mut p.phase
        else {
            return Ok(PacketOutcome::Denied);
        };
        if matches!(frame, [0x86, 0, 13 | 14, ..]) {
            let elapsed_ms = ms.saturating_sub(*movement_clock);
            let sill = p.climb.and_then(|c| c.ready(&self.doors, &p.downloads, ms));
            let mut received = [None; WALK_CHUNKS];
            let (x, y, _) = pos.tile();
            let mut n = 0;
            for cx in (x - WALK_RADIUS).div_euclid(8)..=(x + WALK_RADIUS).div_euclid(8) {
                for cy in (y - WALK_RADIUS).div_euclid(8)..=(y + WALK_RADIUS).div_euclid(8) {
                    if p.downloads.received_chunk((cx, cy)) {
                        received[n] = Some((cx, cy));
                        n += 1;
                    }
                }
            }
            let Ok(result) = self.app.handle_movement(
                admission,
                frame,
                ms,
                MovementPolicy::Stock {
                    excluded:if assets.settings.safehouse_trespass {0} else {
                        self.safehouses.excluded_tiles(id.owner,pos.tile(),assets.settings.safehouse_disable_connected)
                    },
                    elapsed_ms,
                    sill,
                    received,
                },
            ) else {
                return Ok(PacketOutcome::Malformed);
            };
            if !matches!(result.status, MovementStatus::NoOp { .. }) {
                p.climb = None;
            }
            p.motion = survival::Motion::accepted(&frame[3..], result.status);
            if let MovementStatus::Blocked { authoritative, reason } = result.status
                && matches!(result.queued, crate::outbox::QueueDecision::Enqueued { replaced: false })
                && p.queued_corrections < 8
                && let Ok(report) = crate::network::decode_player_movement(&frame[3..])
            {
                let sample = report.prediction;
                let dx = sample.x.floor() - authoritative.0 as f32;
                let dy = sample.y.floor() - authoritative.1 as f32;
                let dz = sample.z - authoritative.2 as f32;
                eprintln!("Movement blocked: reason={reason:?} dx={dx} dy={dy} dz={dz} elapsed_ms={elapsed_ms}");
                if let StepBlock::ClosedEdge { from, dir } = reason {
                    eprintln!("  crossing: {}", self.app.world().explain_crossing(from, dir));
                }
            }
            if let MovementStatus::Moved { from, to } = result.status {
                let pos = standing(&self.app, to)?;
                self.app
                    .checkpoint(admission)
                    .map_err(|e| io::Error::other(format!("move checkpoint: {e:?}")))?;
                record.profile.as_mut().expect("active profile").position = pos;
                p.moves += 1;
                // Preserve sub-step time across uneven packet intervals. Idle
                // time must never fund a second full movement burst.
                let steps = u64::from(from.0.abs_diff(to.0).max(from.1.abs_diff(to.1)));
                if steps > 2 {
                    p.long_moves += 1;
                }
                let carry = elapsed_ms.saturating_sub(steps * WALK_STEP_MS).min(WALK_STEP_MS - 1);
                *movement_clock = ms.saturating_sub(carry);
                let promoted = p.downloads.recenter(&self.map, pos, *range);
                p.loaded_cells.recenter_cells(&self.map,pos.x,pos.y,*range);
                p.loaded_cells.enqueue_cells(&mut p.out);
                self.storage.prune_evicted(p);
                if promoted {
                    self.reconcile(p);
                }
            }
            return Ok(PacketOutcome::Accepted);
        }
        if p.out.len() > 256 {
            return Ok(PacketOutcome::Stale);
        }
        Ok(match frame {
            [0x86, 0, 216, b @ ..] => PacketOutcome::from_strict(self.map.objects(&mut p.downloads, b)),
            [0x86, 0, 198, ..] => PacketOutcome::from_valid(
                frame.len() <= 2048
                    && stock::command_route(frame) == Some(stock::LOG_COMMAND),
            ),
            [0x86, 0, 208] => PacketOutcome::Accepted,
            // These notifications are not yet replicated. Never
            // install a client-proposed skill, item or device.
            [0x86, 0, 210, 0, b @ ..] => PacketOutcome::from_strict(
                (4..=132).contains(&b.len())
                    && b.len().is_multiple_of(4)
                    && u32::from_be_bytes(b[..4].try_into().unwrap()) as usize == b.len() / 4 - 1,
            ),
            [0x86, 1, 41, 0, b @ ..] => PacketOutcome::from_strict(b.len() == 20),
            [0x86, 1, 37, _, _, _, _, 0..=1, 0..=1] => PacketOutcome::Accepted,
            _ => PacketOutcome::Unsupported,
        })
    }

    fn enter(&mut self, p: &mut Peer, pos: Position, range: u8, ms: u64) -> io::Result<bool> {
        let Some(ready) = self.map.readiness(pos.x, pos.y, range) else {
            return Ok(false);
        };
        if !p.downloads.has_center() {
            return Ok(false);
        }
        let id = p.id.expect("verified peer");
        if let Some(prior) = &self.records[&id.owner].profile
            && survival::dead(&prior.body)? != p.created.is_some()
        {
            return Ok(false);
        }
        if let Some(choice)=p.respawn
            && (p.created.is_none() || pos!=choice.place || !self.respawn_current(id.owner,choice)
                || !p.downloads.received_chunk((i32::from(pos.x).div_euclid(8),i32::from(pos.y).div_euclid(8))))
        {return Ok(false)}
        let bound=self.records[&id.owner].profile.as_ref().map_or(pos,|prior|prior.position);
        let Ok(entry) = self.app.admit(
            PeerAddr(p.link.addr.to_string()),
            Authorization::Principal(id.owner),
        ) else {
            return Ok(false);
        };
        let admitted_position = match standing(&self.app, entry.tile) {
            Ok(position) => position,
            Err(error) => {
                let _ = self.app.disconnect(&entry.admission);
                return Err(error);
            }
        };
        if entry.slot >= self.pack.assets.settings.capacity
            || admitted_position != bound
        {
            let _ = self.app.disconnect(&entry.admission);
            return Err(io::Error::other(
                "stock position or slot disagrees with authoritative world",
            ));
        }
        if let Some(body) = p.created.take() {
            if let Some(prior) = &self.records[&id.owner].profile {
                let change=if p.respawn.is_some() {
                    self.app.replace_at(&entry.admission,bound.tile(),pos.tile(),&prior.body,&body)
                } else {
                    self.app.store().update_characters([(id.owner,prior.body.as_slice(),body.as_slice())])
                        .map_err(io::Error::other)
                };
                if let Err(error)=change {
                    let _=self.app.disconnect(&entry.admission);
                    return Err(error)
                }
            } else {
                if let Err(error) = self.app.commit_player(&entry.admission, Some(&body)) {
                    let _ = self.app.disconnect(&entry.admission);
                    return Err(io::Error::other(format!("first entry: {error:?}")));
                }
            }
            self.records.get_mut(&id.owner).unwrap().profile = Some(StockProfile {
                position: pos,
                body,
            });
        }
        p.respawn=None;
        p.downloads.recenter(&self.map, pos, range);
        p.entries += 1;
        p.phase = Phase::Active {
            admission: entry.admission,
            range,
            movement_clock: ms,
        };
        p.loaded_cells=terrain::ClientCells::entry(pos.x,pos.y,range,ready);
        p.loaded_cells.enqueue_cells(&mut p.out);
        stock::enqueue_entry_chat(&mut p.out);
        p.out.push_back(self.connected(id, true)?);
        Ok(true)
    }
}
