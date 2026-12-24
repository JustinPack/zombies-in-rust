//! Rest transitions belong to one admission. Walk duration comes only from
//! accepted changes of tile. Never relay the client's flags or coordinates.
use super::*;
use crate::network::{PredictionKind, decode_player_movement};
use crate::outbox::MovementStatus;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pose {
    #[default]
    Standing,
    Ground,
    Sleeping(u64),
}
impl Pose {
    pub(super) fn asleep(self) -> bool {
        matches!(self, Self::Sleeping(_))
    }
    pub(super) fn sleeping_for(self, last: u64) -> u64 {
        match self {
            Self::Sleeping(until) => until.saturating_sub(last),
            _ => 0,
        }
    }
    pub(super) fn asleep_hours(self, last: u64, minutes: f64) -> f32 {
        let Self::Sleeping(until) = self else { return 0. };
        let elapsed = ((minutes * 40_000.) as u64).saturating_sub(until.saturating_sub(last));
        (elapsed as f64 / (minutes * 2_500.)) as f32
    }
}

// Server clock age rolls over at 07:00. Resolve the next crossing
// once, even if game time passes midnight between survival ticks.
// A restored sleep bit or movement update never arms a schedule.
#[derive(Clone, Copy)]
pub(super) struct WakeTarget {
    pub(super) hour: f32,
    pub(super) due: u64,
}
impl WakeTarget {
    pub(super) fn schedule(hour: f32, now: u64) -> Option<Self> {
        if hour < 0. { return None; }
        let seconds = (f64::from(hour) * 3600.).ceil() as u64;
        let local = (now % 86_400 + 7 * 3600) % 86_400;
        let delta = if seconds > local { seconds - local } else { seconds + 86_400 - local };
        Some(Self { hour, due: now.saturating_add(delta) })
    }
}

#[derive(Default, Clone, Copy)]
pub(super) enum Gait {
    #[default]
    Walk,
    Sneak,
    Run,
    Sprint,
}
impl Gait {
    // Re-evaluate each simulation interval. A long sequence of admitted
    // movements can cross the warning thresholds before publication.
    pub(super) fn with_endurance(self, reserve: f32) -> Self {
        match self {
            Self::Sprint if reserve <= 0.5 => Self::Walk,
            Self::Run if reserve <= 0.25 => Self::Walk,
            other => other,
        }
    }
}
impl Life {
    // A move records accepted on-foot motion for this admission.
    // Stop snapshots after a no-op or a full idle commit.
    pub(super) fn observed_gait(&self) -> Option<Gait> {
        if self.pose != Pose::Standing
            || self.vitals.overall() <= 0.
            || self.last.saturating_sub(self.last_step?) > 400
        {
            return None;
        }
        self.last_gait.map(|g| g.with_endurance(self.vitals.stats[3]))
    }
}

// The currently supported worn slots do not include gloves, and the
// server does not infer a client-only ladder transition from input.
fn rope_speed(progress: &progression::Progress, levels: &[u8; 26], down: bool) -> f32 {
    let mut rank = i32::from(progress.level("Strength").max(progress.level("Fitness")));
    rank -= i32::from(levels[16] + levels[0] + levels[14]);
    if !down {
        rank -= i32::from(levels[15]);
        if progress.has_trait("obese") {
            rank -= 2;
        } else if progress.has_trait("overweight") {
            rank -= 1;
        }
    }
    if progress.has_trait("allthumbs") {
        rank -= 1;
    } else if progress.has_trait("dextrous") {
        rank += 1;
    }
    for trait_name in ["burglar", "gymnast"] {
        if progress.has_trait(trait_name) {
            rank += 1;
        }
    }
    let offset = [-0.12, -0.11, -0.1, -0.09, 0., 0., 0.02, 0.05, 0.07, 0.09, 0.12];
    (0.16 + offset[rank.clamp(0, 10) as usize]) * 0.5
}

impl Simulation {
    pub(in crate::server) fn mobility(
        &self,
        owner: OwnerId,
        body: &[u8],
        levels: &[u8; 26],
    ) -> Option<([bool; 5], [f32; 5])> {
        let life = self.lives.get(&owner)?;
        let gait = life.observed_gait();
        let sneaking = matches!(gait, Some(Gait::Sneak));
        let walking = matches!(gait, Some(Gait::Walk | Gait::Sneak));
        let running = matches!(gait, Some(Gait::Run)) && levels[0] < 3;
        let sprinting = matches!(gait, Some(Gait::Sprint)) && levels[0] < 2;
        let turn = if sprinting { 0.75 } else if running { 0.8 } else { 1. };
        let injury = life.layout.foot_injury(body);
        let limp = if sneaking && injury.abs() > 0.1 {
            0.6 // Free crouch. The native host has no wall-crouch state.
        } else {
            1.
        };
        let climb = |down| rope_speed(&life.layout.progress, levels, down);
        Some((
            [gait.is_some(), walking, sneaking, running, sprinting],
            [turn, limp, climb(false), climb(true), injury],
        ))
    }
}
#[derive(Clone, Copy)]
pub(in crate::server) struct Motion {
    pub(in crate::server) moved: bool,
    distance: f32,
    displacement: [f32; 2],
    gait: Gait,
    sleep: bool,
    idle: bool,
    auto_drink: bool,
    on_foot: bool,
}
impl Motion {
    pub(in crate::server) fn accepted(body: &[u8], status: MovementStatus) -> Option<Self> {
        let packet = decode_player_movement(body).ok()?;
        let p = packet.prediction;
        if packet.reported_slot.0 != 0 || packet.disconnected || !p.speed.is_finite() {
            return None;
        }
        let flags = packet.flags as u16;
        let (moved, displacement) = match status {
            MovementStatus::Blocked { .. } => return None,
            MovementStatus::Moved { from, to } => {
                // Use only committed tile centers, never the reported yaw.
                (true, [to.0 as f32 - from.0 as f32, to.1 as f32 - from.1 as f32])
            }
            MovementStatus::NoOp { tile } => {
                // The movement policy can also return NoOp for an early
                // report on a different tile. Such reports confer no rest.
                if p.x.floor() != tile.0 as f32 || p.y.floor() != tile.1 as f32 {
                    return None;
                }
                (false, [0.; 2])
            }
        };
        let [dx, dy] = displacement;
        let gait = if flags & 16 != 0 {
            Gait::Sprint
        } else if flags & 8 != 0 {
            Gait::Run
        } else if flags & 1 != 0 {
            Gait::Sneak
        } else {
            Gait::Walk
        };
        Some(Self {
            moved,
            distance: (dx * dx + dy * dy).sqrt(),
            displacement,
            gait,
            sleep: flags & 4 != 0,
            idle: !moved
                && matches!(p.kind, PredictionKind::Static | PredictionKind::Moving)
                && p.speed == 0.
                && flags & !(4 | (1 << 14)) == 0,
            auto_drink: flags & (1 << 14) != 0,
            on_foot: moved && matches!(p.kind, PredictionKind::Moving | PredictionKind::Static)
                && flags & !(1 | 8 | 16 | (1 << 8) | (1 << 14)) == 0,
        })
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Steps {
    durations: [u64; 4],
}
impl Steps {
    pub(super) fn add(&mut self, gait: Gait, elapsed: u64) {
        self.durations[gait as usize] += elapsed;
    }
    pub(super) fn take(&mut self, limit: u64) -> (Option<Gait>, u64) {
        for gait in [Gait::Walk, Gait::Sneak, Gait::Run, Gait::Sprint] {
            let duration = &mut self.durations[gait as usize];
            if *duration != 0 {
                let dt = limit.min(*duration);
                *duration -= dt;
                return (Some(gait), dt);
            }
        }
        (None, limit)
    }
}
pub(super) struct Activity<'a> {
    pub(super) steps: Steps,
    pub(super) sleeping: u64,
    pub(super) seated: bool,
    pub(super) vehicle: bool,
    pub(super) clothing: f32,
    pub(super) work: exertion::Cursor<'a>,
    pub(super) load: f32,
    pub(super) stress: f32,
    pub(super) threat: Threat,
    pub(super) acting: bool,
    pub(super) combat: bool,
}
impl Peer {
    pub(in crate::server) fn timed_work(&self) -> bool {
        self.transactions.in_progress()
            || self.wardrobe.in_progress()
            || self.meals.in_progress()
            || self.handcraft.in_progress()
            || self.treatment.in_progress()
            || self.consolidation.in_progress()
            || self.actions.in_progress()
            || self.workout.effort().is_some()
    }
}

pub(super) enum Commit {
    Tick,
    Save,
    Depart(usize),
    ClientWoke(usize),
    Change(usize, Pose),
}

fn wake(id: Identity) -> Vec<u8> {
    let mut frame = crate::server::network_frame::PacketKind::WakeUpPlayer.start_packet();
    frame.extend(id.online().to_be_bytes());
    frame
}
impl Host<'_> {
    pub(in crate::server) fn rest_image(&self, who: Identity, pos: Position) -> Option<Vec<u8>> {
        match self.survival.lives.get(&who.owner)?.pose {
            Pose::Sleeping(_) => Some(pos.motion(who.online(), true)),
            Pose::Ground => Some(climb::seated(who.online(), pos, true)),
            Pose::Standing => self.active_exercise_image(who, pos),
        }
    }
    fn pose(&self, i: usize) -> Option<Pose> {
        let p = &self.live[i];
        let life = self.survival.lives.get(&p.active()?.owner)?;
        (p.link == life.link).then_some(life.pose)
    }
    pub(super) fn publish_pose(&mut self, i: usize, old: Pose, new: Pose, client_woke: bool) {
        let Some((id, pos, _)) = self.world.viewer(&self.live[i]) else {
            return;
        };
        if new != Pose::Standing {
            self.live[i].cancel_workout(true);
            self.show_workout(i);
        }
        if new.asleep() {
            let p = &mut self.live[i];
            p.cancel_transfer(true);
            p.cancel_action(true);
            p.cancel_meal(true);
            p.cancel_treatment(true);
            p.cancel_handcraft(true);
            p.cancel_cargo_door(true);
            p.cancel_reading(true);
            p.cancel_consolidation(true);
            p.cancel_clothing();
            p.climb = None;
            let link = p.link;
            self.survival.clinic.forget(link);
            self.cancel_trade_for(link);
        }
        if old.asleep() && !client_woke {
            // A locally initiated wake already ran the local wake effects.
            // Replay them on the owner only for a server interruption.
            self.live[i].notify(wake(id));
        }
        let now = self.rest_image(id, pos);
        for (j, peer) in self.live.iter_mut().enumerate() {
            if i == j
                || !self
                    .world
                    .viewer(peer)
                    .is_some_and(|(_, center, width)| center.relevant(pos, width))
            {
                continue;
            }
            if old.asleep() {
                peer.notify(wake(id));
            } else if old == Pose::Ground {
                peer.notify(climb::seated(id.online(), pos, false));
            }
            if let Some(frame) = &now {
                peer.notify(frame.clone());
            }
        }
    }
    fn change_pose(&mut self, i: usize, next: Pose, ms: u64) -> io::Result<()> {
        let p = &self.live[i];
        let Some((id, pos, _)) = self.world.viewer(p) else {
            return Ok(());
        };
        let life = self.survival.lives.get_mut(&id.owner).ok_or_else(invalid)?;
        if life.link != p.link || life.pose == next || life.pose.asleep() && next.asleep() {
            return Ok(());
        }
        let (x, y, _) = pos.tile();
        if next != Pose::Standing
            && (p.overflow
                || p.climb.is_some()
                || life.strike.is_some()
                || ms < life.next_rest
                || self.fleet.occupied(p.link).is_some()
                || !p
                    .downloads
                    .received_chunk((x.div_euclid(8), y.div_euclid(8)))
                || next.asleep() && !self.survival.rules.sleep_allowed)
        {
            if next.asleep() && ms >= life.next_correction {
                life.next_correction = ms.saturating_add(1000);
                self.live[i].notify(wake(id));
            }
            return Ok(());
        }
        if next.asleep() {
            // Settle eligible elapsed work before the saved sleep bit or
            // the clinic and inventory reservations are changed. Both
            // stop paths retire their requests before a later client stop.
            self.interrupt_meal(i, ms, true)?;
            self.interrupt_reading(i, ms, true)?;
        }
        // Advance just this player under the old mode up to the transition
        // instant. Commit body, pose, notifications and damage in that order.
        self.commit_lives(ms, Commit::Change(i, next))
    }
    pub(in crate::server) fn rest_request(
        &mut self,
        i: usize,
        frame: &[u8],
        ms: u64,
    ) -> io::Result<Option<bool>> {
        let Some(current) = self.pose(i) else {
            return Ok(None);
        };
        if let [134, 0, 96, body @ ..] = frame {
            if body != [0, 0] {
                return Ok(Some(false));
            }
            if current.asleep() {
                self.commit_lives(ms, Commit::ClientWoke(i))?;
            }
            return Ok(Some(true));
        }
        if let [134, 0, 87, b @ ..] = frame
            && b.len() <= 512
            && let Some((id, pos, _)) = self.world.viewer(&self.live[i])
            && let Some(enter) = climb::ground(b, id.online(), pos)
        {
            if enter || current == Pose::Ground {
                self.change_pose(i, if enter { Pose::Ground } else { Pose::Standing }, ms)?;
            }
            return Ok(Some(true));
        }
        // Sleep entry retired the timed queues. A delayed Stop packet has
        // no work left to cancel and is not an authenticated wake request.
        if current.asleep() && matches!(frame, [134, 0, 121 | 122, _, 0, 0, 0]) {
            return Ok(Some(true));
        }
        let stand = matches!(frame, [134, 0, 68 | 78 | 79 | 81..=83 | 87, ..]);
        // Legacy 90 and 91 are correction-only replies to the sender.
        // Leave their validation to the normal handlers without waking.
        let action = matches!(frame,
            [134, 0, 17 | 19 | 24 | 35..=37 | 120..=123 | 140 | 141 | 143 | 149 | 197 | 198 | 210 | 214, ..]
            | [134, 1, 5..=10 | 39, ..]);
        if current != Pose::Standing && (stand || current.asleep() && action) {
            self.change_pose(i, Pose::Standing, ms)?;
            if self.live[i].active().is_none() {
                return Ok(Some(true));
            }
        }
        Ok(None)
    }
    pub(in crate::server) fn movement_activity(
        &mut self,
        i: usize,
        id: Identity,
        moved: bool,
        ms: u64,
    ) -> io::Result<()> {
        let committed = self.live[i].motion.take().filter(|v| v.moved == moved);
        let mut footfall = None;
        if let Some(input) = committed
            && let Some(life) = self.survival.lives.get_mut(&id.owner)
        {
            // Preference changes wait for the next checkpoint. They never
            // replenish water, skip a timer or select an item themselves.
            life.auto_drink = input.auto_drink;
            if !moved {
                life.last_gait = None;
            }
        }
        if moved {
            self.change_pose(i, Pose::Standing, ms)?;
            if let Some(life) = self.survival.lives.get_mut(&id.owner) {
                let mut gait = committed.map(|m| m.gait).unwrap_or_default()
                    .with_endurance(life.vitals.stats[3]);
                if matches!(gait, Gait::Sprint)
                    && self.world.inventory.is_none()
                    && self.world.storage.held_no_sprint(
                        &self.world.pack.items,
                        &self.world.controls,
                        id.owner,
                    )
                {
                    gait = Gait::Walk;
                }
                let elapsed = life.walk(ms, gait);
                life.last_gait = None;
                if let Some(motion) = committed.filter(|m| m.on_foot)
                    && life.link == self.live[i].link
                    && life.strike.is_none()
                    && life.vitals.overall() > 0.
                    && self.fleet.occupied(life.link).is_none()
                    && self.live[i].climb.is_none()
                {
                    life.last_gait = Some(gait);
                    life.last_distance = motion.distance;
                    if motion.distance > 0. {
                        life.forward = motion.displacement.map(|d| d / motion.distance);
                    }
                    life.momentum = Life::movement_momentum(life.momentum, true, elapsed);
                    let burden = || {
                        let body = &self.world.records.get(&id.owner)?.profile.as_ref()?.body;
                        let capacity = life.layout.max_weight(body, &life.vitals);
                        inventory::carried_load(&self.world, id.owner, body, capacity)
                    };
                    life.practice.on_move(ms, gait, life.vitals.stats[3], burden)?;
                    self.survival.travel.player_step(gait, motion.distance);
                    if motion.distance > 0.
                        && let Some((viewer, pos, _)) = self.world.viewer(&self.live[i])
                        && viewer.owner == id.owner
                    {
                        let tile = pos.tile();
                        let indoors = self.world.power.room_key(tile).is_some();
                        if let Some(radius) = metabolism::footstep(&life.layout, gait, indoors)? {
                            footfall = Some((tile, radius));
                        }
                    }
                } else {
                    life.momentum = Life::movement_momentum(life.momentum, false, elapsed);
                }
            }
            self.examinations(ms);
            if let Some((tile, radius)) = footfall {
                self.population.hear_step(id.online(), tile, radius, ms);
                self.script_world_sound(id, tile, i32::from(radius), i32::from(radius));
            }
        } else if let Some(input) = committed {
            if input.sleep && input.idle {
                let duration = (self.survival.rules.minutes * 40_000.) as u64;
                self.change_pose(i, Pose::Sleeping(ms.saturating_add(duration)), ms)?;
            } else if self.pose(i).is_some_and(Pose::asleep) {
                if input.sleep {
                    self.change_pose(i, Pose::Standing, ms)?;
                } else {
                    self.commit_lives(ms, Commit::ClientWoke(i))?;
                }
            }
        }
        Ok(())
    }
}
