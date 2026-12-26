//! Active players own one native survival simulation per admission. SQLite
//! holds the actual v251 body, never a second inventory or client snapshot.
mod body;
mod corpses;
mod drinking;
pub(super) mod encounters;
mod exertion;
pub(in crate::server) use exertion::Exertion;
mod exposure;
mod history;
mod learning;
mod medical;
pub(in crate::server) mod met;
mod metabolism;
mod moodles;
mod observation;
pub(super) mod progression;
mod reading;
mod recovery;
mod print_history;
pub(super) use print_history::PrintRead;
mod rest;
mod thermal;
pub(in crate::server) mod weight;

use super::*;
pub(super) use body::{Exercise, regularity_gain};
use body::{Layout, Strike};
use encounters::{Sight, Threat};
pub(super) use metabolism::Rules;
use metabolism::{INFECTION, PAIN, STATS, THIRST, Vitals};
pub(super) use rest::Motion;
use rest::{Activity, Commit, Gait, Pose, Steps};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "inconsistent v251 player state")
}
fn load(body: &[u8]) -> io::Result<(Layout, Vitals)> {
    let layout = Layout::parse(body).ok_or_else(invalid)?;
    let v = layout.read(body).ok_or_else(invalid)?;
    Ok((layout, v))
}
pub(super) fn xp(body: &[u8]) -> Option<&[u8]> {
    body.get(Layout::parse(body)?.xp)
}
pub(super) fn outfit_offsets(body: &[u8]) -> Option<(usize, u8, usize)> {
    Some(Layout::parse(body)?.outfit)
}
pub(super) fn character_info(body: &[u8]) -> io::Result<CharacterInfo> {
    let (_, v) = load(body)?;
    Ok(CharacterInfo {
        hours_survived: v.hours,
        health: v.overall(),
    })
}
pub(super) fn dead(body: &[u8]) -> io::Result<bool> {
    Ok(character_info(body)?.health <= 0.)
}
pub(super) fn has_dressing(body: &[u8], part: u8, name: &str) -> bool {
    Layout::parse(body).is_some_and(|layout| layout.matches_dressing(body, part, name))
}

pub(super) struct Simulation {
    rules: Rules,
    travel: observation::Travel,
    exposure: corpses::Exposure,
    lives: HashMap<OwnerId, Life>,
    clinic: medical::Clinic,
    failure: Option<io::Error>,
}
impl Simulation {
    // Reparse variable-length body sections before writing. Hold the new
    // offsets privately until the same prior image has committed in SQLite.
    pub(super) fn relayout(
        &mut self,
        owner: OwnerId,
        body: &[u8],
    ) -> io::Result<impl FnOnce() + use<'_>> {
        let (layout, mut vitals) = load(body)?;
        let life = self.lives.get_mut(&owner).ok_or_else(invalid)?;
        vitals.keep_precision(&life.vitals);
        Ok(move || {
            life.note_awards(&layout, true);
            life.layout = layout;
            life.vitals = vitals;
        })
    }
    pub(super) fn summary(&self, owner: OwnerId) -> Option<(f64, f32)> {
        let v = &self.lives.get(&owner)?.vitals;
        Some((v.hours, v.overall()))
    }
    pub(super) fn organizing(&self, owner: OwnerId) -> Option<i8> {
        let progress = &self.lives.get(&owner)?.layout.progress;
        Some(if progress.has_trait("organized") {
            1
        } else if progress.has_trait("disorganized") {
            -1
        } else {
            0
        })
    }
    // Express the transfer time multiplier in halves. Both effects apply
    // independently when an imported profile has both traits.
    pub(super) fn transfer_halves(&self, owner: OwnerId) -> Option<u64> {
        let progress = &self.lives.get(&owner)?.layout.progress;
        let mut halves = if progress.has_trait("dextrous") { 1 } else { 2 };
        if progress.has_trait("allthumbs") {
            halves *= 2;
        }
        Some(halves)
    }
    pub(super) fn sleeping(&self, owner: OwnerId) -> bool {
        self.lives
            .get(&owner)
            .is_some_and(|life| life.pose.asleep())
    }
    pub(super) fn can_eat(&self, owner: OwnerId, link: Connection) -> bool {
        self.lives.get(&owner).is_some_and(|life| {
            life.link == link
                && !life.pose.asleep()
                && life.vitals.overall() > 0.
                && life.vitals.fed <= 3200.
        })
    }
    pub(super) fn meal_duration(&self, owner: OwnerId, base: u64) -> Option<u64> {
        let life = self.lives.get(&owner)?;
        let unhappy = 4 + u64::from(life.vitals.unhappy_level());
        let drunk = 4 + u64::from(life.vitals.drunk_level());
        if base <= 20 {
            return Some(base);
        }
        let delay = life.vitals.thermal.action_time();
        Some((base as f64 * (unhappy * drunk) as f64 * f64::from(delay) / 16.) as u64)
    }
    pub(super) fn meal_correction(
        &self,
        id: Identity,
        link: Connection,
        body: &[u8],
    ) -> Option<Vec<u8>> {
        let life = self.lives.get(&id.owner)?;
        (life.link == link && life.vitals.overall() > 0.)
            .then(|| life.layout.stats_frame(body, id.online()))
    }
    pub(super) fn can_dry(&self, id: Identity, link: Connection) -> bool {
        self.lives.get(&id.owner).is_some_and(|life| {
            life.link == link && !life.pose.asleep() && life.vitals.overall() > 0.
                && life.vitals.stats[21] > 0.
        })
    }
    // Stage every elapsed server callback against the preceding saturation.
    // Neither body-part readings nor live stats change until the same durable
    // write also consumes the corresponding towel charges.
    pub(super) fn prepare_drying<'a>(
        &'a mut self,
        id: Identity,
        link: Connection,
        body: &mut [u8],
        uses: u8,
    ) -> Option<impl FnOnce(&mut Peer) + use<'a>> {
        if !(1..=10).contains(&uses) || !self.can_dry(id, link) { return None; }
        let life = self.lives.get_mut(&id.owner)?;
        let mut next = life.vitals.clone();
        for _ in 0..uses {
            let amount = next.stats[21] / 10.;
            if !amount.is_finite() || amount <= 0. { return None; }
            life.layout.adjust_wetness(body, &mut next, -amount)?;
        }
        if !next.valid() { return None; }
        life.layout.project(body, &next);
        let maximum = life.layout.max_weight(body, &next);
        let damage = life.layout.damage_frame(body, id.online(), maximum, life.corpse_rate);
        let stats = life.layout.stats_frame(body, id.online());
        Some(move |p: &mut Peer| {
            life.vitals = next;
            p.notify(damage);
            p.notify(stats);
        })
    }

    pub(super) fn prepare_meal<'a>(
        &'a mut self,
        id: Identity,
        body: &mut [u8],
        food: inventory::Food,
        share: f32,
        utensil: bool,
    ) -> io::Result<([f32; 5], impl FnOnce(&mut Peer) + use<'a>)> {
        let life = self.lives.get_mut(&id.owner).ok_or_else(invalid)?;
        let mut next = life.vitals.clone();
        let infected = life.layout.infected(body) || next.stats[INFECTION] > 0.;
        next.eat(food, share, utensil, &life.layout.progress, infected)?;
        // These fields are part of the same stored character image as
        // nutrition. Apply them only to the pending meal transaction.
        next.pain_reduction += food.pain_reduction() * share;
        next.cold.reduction += food.flu_reduction() as f32 * share;
        let power = food.reduce_infection_power();
        if power > 0. {
            next.reduce_infection = power;
        }
        if !next.valid() {
            return Err(invalid());
        }
        life.layout.project(body, &next);
        let frames = life.layout.meal_frames(body, id.online());
        // Eating changes no offsets and does not advance the simulation tick:
        // pending footsteps, noise and contacts still belong to the next step.
        Ok((next.nutrition_image(), move |p: &mut Peer| {
            life.vitals = next;
            for frame in frames {
                p.notify(frame);
            }
        }))
    }
    pub(super) fn perks(&self, id: Identity) -> Option<Vec<u8>> {
        let mut frame = crate::server::network_frame::PacketKind::SyncPerks.start_packet();
        frame.extend(id.online().to_be_bytes());
        let progress = &self.lives.get(&id.owner)?.layout.progress;
        for skill in ["Sneak", "Strength", "Fitness"] {
            frame.extend(i32::from(progress.level(skill)).to_be_bytes());
        }
        Some(frame)
    }
    // A valid authoritative hit records bounded combat exertion and leaves
    // health/injury state untouched unless the body itself is already dead.
    pub(super) fn combat_hit(&mut self, owner: OwnerId, ms: u64, condition: u8, _weapon: &str) -> bool {
        let Some(life) = self.lives.get_mut(&owner) else { return false; };
        if life.vitals.overall() <= 0. { return false; }
        life.work.record(Exertion::combat(ms, condition));
        true
    }
    // A barefoot glass step mutates the committed body image and returns
    // the health/stats frames only after the caller can stage persistence.
    pub(super) fn glass_step(
        &mut self,
        id: Identity,
        link: Connection,
        body: &mut Vec<u8>,
        _ms: u64,
    ) -> Option<Vec<Vec<u8>>> {
        let life = self.lives.get_mut(&id.owner)?;
        if life.link != link || life.vitals.overall() <= 0. || life.pose.asleep() {
            return None;
        }
        let mut next = life.vitals.clone();
        if !life.layout.glass_wound(body, &mut next) {
            return None;
        }
        life.vitals = next;
        let stats = life.layout.stats_frame(body, id.online());
        let health = life.vitals.health_frame(id.online());
        Some(vec![stats, health])
    }
    pub(super) fn contact(&mut self, owner: OwnerId, count: u8, ms: u64) {
        let Some(life) = self.lives.get_mut(&owner) else {
            return;
        };
        if ms < life.next_contact || life.strike.is_some() {
            return;
        }
        // Real elapsed cooldown, not the frequency of simulation packets.
        life.next_contact = ms.saturating_add(2000);
        match Strike::contact(count, &life.layout.progress, self.rules) {
            Ok(strike) => life.strike = Some(strike),
            Err(err) => {
                self.failure.get_or_insert(err);
            }
        }
    }
    pub(super) fn hear(&mut self, owner: OwnerId, strength: f32) {
        if let Some(life) = self.lives.get_mut(&owner) {
            life.noise = (life.noise + strength * 0.00002).min(1.);
        }
    }
    pub(super) fn new(rules: Rules) -> Self {
        Self {
            rules,
            travel: observation::Travel::default(),
            exposure: corpses::Exposure::default(),
            lives: HashMap::new(),
            clinic: medical::Clinic::default(),
            failure: None,
        }
    }
}
// The issued appearance and clothing definitions are immutable during
// a session. Worn slots and held items are sampled on every step.
struct ClothingEffects {
    issued: [(f32, f32); 3],
    stains: starter::Stains,
    factor: f32,
}
pub(in crate::server) struct WornEffects {
    pub clothing: f32,
    pub bags: f32,
    pub defense: f32,
}
impl ClothingEffects {
    fn from_profile(world: &WorldHost<'_>, body: &[u8], factor: f32) -> Self {
        let mut issued = [(0., 0.); 3];
        if let Some(rows) = starter::worn_ids(body) {
            for (slot, (_, registry)) in issued.iter_mut().zip(rows) {
                *slot = world.pack.items.worn_clothing_modifiers(registry);
            }
        }
        Self { issued, factor, stains: starter::admitted_blood(body).unwrap_or_default() }
    }
    fn stain_penalty(&self, index: usize, mask: u8) -> i32 {
        let stained = |marks: &[u32; 3]| marks.iter().enumerate()
            .any(|(layer, &bits)| mask & (1 << layer) != 0 && bits & (1 << index) != 0);
        let dirty = if stained(&self.stains.dirty) { 20000 } else { 0 };
        let bloody = if stained(&self.stains.bloody) { 24000 } else { 0 };
        dirty + bloody
    }
    fn blood_stress(&self, world: &WorldHost<'_>, owner: OwnerId, layout: &Layout) -> f32 {
        if !layout.progress.has_trait("hemophobic") {
            return 0.;
        }
        let mut total = 0.;
        for i in [0, 2, 1] {
            if layout.outfit.1 & (1 << i) != 0 {
                total += self.stains.blood[i];
            }
        }
        if world.inventory.is_none() {
            total += world.storage.held_blood(&world.pack.items, &world.controls, owner);
        }
        total += self.stains.blood[3];
        // The survival step already applies multiplier * deltaMinutesPerDay.
        // Only this stress source divides the multiplier by 0.8.
        (f64::from(total) * 0.0000003333 / f64::from(0.8_f32)) as f32
    }
    fn sample_worn(&self, world: &WorldHost<'_>, owner: OwnerId, mask: u8) -> WornEffects {
        let (mut clothing, bags, mut defense) = if world.inventory.is_none() {
            world.storage.worn_modifiers(&world.pack.items, &world.controls, owner)
        } else {
            (0., 0., 0.)
        };
        for (slot, &(discomfort, protection)) in self.issued.iter().enumerate() {
            if mask & (1 << slot) != 0 {
                clothing += discomfort;
                defense = defense.max(protection);
            }
        }
        WornEffects { clothing: clothing * self.factor, bags, defense: defense.clamp(0., 100.) }
    }
}
impl Simulation {
    pub(in crate::server) fn admitted_profile_flags(&self, owner: OwnerId, link: Connection) -> Option<&[u8]> {
        let life = self.lives.get(&owner)?;
        (life.link == link).then_some(life.layout.selected_flags.as_ref())
    }
    pub(in crate::server) fn worn_effects(&self, world: &WorldHost<'_>, owner: OwnerId) -> Option<WornEffects> {
        let life = self.lives.get(&owner)?;
        Some(life.clothing.sample_worn(world, owner, life.layout.outfit.1))
    }
}
struct Life {
    work: exertion::Schedule,
    clothing: ClothingEffects,
    notices: Option<progression::Notices>,
    perk_halos: Vec<&'static str>,
    part_history: [u8; body::PARTS],
    learned_at: Option<learning::Levels>,
    wound_factor: f32,
    link: Connection,
    strike: Option<Strike>,
    next_contact: u64,
    layout: Layout,
    vitals: Vitals,
    last: u64,
    next_stats: u64,
    moisture: starter::ClothingWetnessSync,
    sight: Sight,
    next_weight: u64,
    last_step: Option<u64>,
    last_gait: Option<Gait>,
    last_distance: f32,
    forward: [f32; 2],
    momentum: f32,
    steps: Steps,
    practice: progression::Practice,
    pose: Pose,
    auto_drink: bool,
    force_awake: bool,
    wake_target: Option<rest::WakeTarget>,
    next_rest: u64,
    next_correction: u64,
    noise: f32,
    next_drink: u64,
    next_symptom: u64,
    active_symptom: u8,
    pending_damage: bool,
    maximum: i32,
    corpse_rate: f32,
    base_exposure: f32,
}
impl Life {
    // Animation observations belong to this admission only. They never
    // select a destination, grant a movement budget or change the wire.
    fn movement_momentum(previous: f32, walking: bool, elapsed: u64) -> f32 {
        let duration = if walking { 0.55 } else { 0.25 };
        let progress = if walking { previous } else { 1. - previous };
        let time = progress * duration + elapsed as f32 / 1000.;
        let alpha = (time / duration).clamp(0., 1.);
        if walking { alpha } else { 1. - alpha }
    }
    fn momentum_at(&self, ms: u64) -> f32 {
        let idle = ms.saturating_sub(self.last_step.unwrap_or(ms));
        if idle == 0 { self.momentum } else { Self::movement_momentum(self.momentum, false, idle) }
    }
    fn walk(&mut self, ms: u64, gait: Gait) -> u64 {
        // Integrate only committed movement. No-op predictions, rejected
        // moves, and high packet rates cannot inflate time in motion.
        let since = self.last_step.unwrap_or(self.last).max(self.last);
        let elapsed = ms.saturating_sub(since).min(400);
        self.steps.add(gait, elapsed);
        self.momentum = self.momentum_at(ms.saturating_sub(elapsed));
        self.vitals.idle_square = 0.;
        self.last_step = Some(ms);
        elapsed
    }
    fn frames(&self, body: &[u8], peer: &mut Peer, stats: bool, health: bool) {
        let online = peer.active().unwrap().online();
        if stats {
            peer.notify(self.layout.stats_frame(body, online));
            peer.notify(self.vitals.effects_frame(online));
        }
        if health {
            peer.notify(self.vitals.health_frame(online));
        }
    }
}
struct Pending {
    learned_at: Option<learning::Levels>,
    discovery: Option<Vec<u8>>,
    index: usize,
    sight: Sight,
    pose: Pose,
    awarded: bool,
    owner: OwnerId,
    next: Vitals,
    wounds: bool,
    wound_layout: Option<Layout>,
    body: Vec<u8>,
    weight: Option<weight::Change>,
    next_weight: u64,
    symptom: Option<exposure::Symptom>,
    corpse_rate: f32,
    base_exposure: f32,
}
impl Host<'_> {
    pub(super) fn stepped_on_glass(&mut self, i: usize, input: &[u8], ms: u64) -> io::Result<PacketOutcome> {
        let Some(id) = self.live[i].active() else { return Ok(PacketOutcome::Denied); };
        let Some((_, pos, _)) = self.world.viewer(&self.live[i]) else { return Ok(PacketOutcome::Stale); };
        let mut rest = input;
        let Some(actor) = crate::server::network_frame::ConnectionPlayer::parse(&self.live[i], &mut rest) else {
            return Ok(PacketOutcome::Malformed);
        };
        if !rest.is_empty() { return Ok(PacketOutcome::Malformed); }
        if actor.player() != id { return Ok(PacketOutcome::Denied); }
        if self.live[i].overflow || self.live[i].out.len() >= MAX_NOTIFICATIONS / 2 {
            return Ok(PacketOutcome::Stale);
        }
        if !self.survival.summary(id.owner).is_some_and(|(_, hp)| hp > 0.) {
            return Ok(PacketOutcome::Denied);
        }
        let (x, y, _) = pos.tile();
        if !self.live[i].downloads.received_chunk((x.div_euclid(8), y.div_euclid(8))) {
            return Ok(PacketOutcome::Stale);
        }
        let owner = id.owner;
        let link = self.live[i].link;
        let Some(profile) = self.world.records.get_mut(&owner).and_then(|r| r.profile.as_mut()) else {
            return Ok(PacketOutcome::Stale);
        };
        let Some(dressed) = starter::dressed(&profile.body) else {
            return Ok(PacketOutcome::Denied);
        };
        // Shoes (the third issued layer) protect the feet; without them the
        // committed foot health is reduced and the frames are published.
        if dressed & 4 != 0 {
            return Ok(PacketOutcome::Accepted);
        }
        let Some(frames) = self.survival.glass_step(id, link, &mut profile.body, ms) else {
            return Ok(PacketOutcome::Stale);
        };
        for frame in frames {
            self.live[i].notify(frame);
        }
        Ok(PacketOutcome::Accepted)
    }
    pub(super) fn begin_life(&mut self, i: usize, ms: u64) -> io::Result<()> {
        let id = self.live[i].active().ok_or_else(invalid)?;
        let profile = self.world.records[&id.owner]
            .profile
            .as_ref()
            .ok_or_else(invalid)?;
        let body = &profile.body;
        let (layout, vitals) = load(body)?;
        if vitals.overall() <= 0. || self.survival.lives.contains_key(&id.owner) {
            return Err(invalid());
        }
        let clothing = ClothingEffects::from_profile(&self.world, body, self.rates.discomfort_factor.unwrap_or(1.));
        let worn = clothing.sample_worn(&self.world, id.owner, layout.outfit.1);
        let (base_exposure, corpse_rate) =
            self.survival
                .exposure
                .rate(self, profile.position.tile(), &layout.progress, worn.defense);
        let maximum = layout.max_weight(body, &vitals);
        let p = &mut self.live[i];
        let stale_sleep = layout.asleep(body);
        let life = Life {
            work: exertion::Schedule::default(),
            clothing,
            notices: self.scripts.is_some().then(progression::Notices::default),
            perk_halos: Vec::new(),
            part_history: layout.remember_parts(body),
            learned_at: None,
            wound_factor: self.rates.wound_factor.unwrap_or_default(),
            link: p.link,
            auto_drink: layout.auto_drink,
            strike: None,
            next_contact: ms.saturating_add(2000),
            layout,
            vitals,
            last: ms,
            next_stats: ms.saturating_add(5000),
            moisture: starter::ClothingWetnessSync::new(ms),
            sight: Sight::default(),
            next_weight: ms.saturating_add(weight::INTERVAL_MS),
            last_step: None,
            last_gait: None,
            last_distance: 0.,
            forward: [0., -1.],
            momentum: 0.,
            steps: Steps::default(),
            practice: progression::Practice::default(),
            pose: if stale_sleep {
                Pose::Sleeping(0)
            } else {
                Pose::Standing
            },
            force_awake: false,
            wake_target: None,
            next_rest: 0,
            next_correction: 0,
            noise: 0.,
            next_drink: 0,
            next_symptom: 0,
            active_symptom: 0,
            pending_damage: false,
            maximum,
            corpse_rate,
            base_exposure,
        };
        let mut xp = crate::server::network_frame::PacketKind::PlayerXp.start_packet();
        xp.extend(id.online().to_be_bytes());
        let start = xp.len();
        xp.extend(&body[life.layout.xp.clone()]);
        life.layout.progress.project_global(&mut xp[start..]);
        p.notify(xp);
        if let Some(frame) = life.layout.injuries_frame(
            &self.world, id.owner, id.online(), body, &life.vitals, self.climate.surface.channels[1],
        ) {
            p.notify(frame);
        }
        p.notify(
            life.layout
                .damage_frame(body, id.online(), maximum, corpse_rate),
        );
        life.frames(body, p, true, true);
        self.survival.lives.insert(id.owner, life);
        if stale_sleep {
            // After a crash the elapsed admission timer is gone. Wake the
            // owner without granting rest for the time spent offline.
            self.commit_lives(ms, Commit::Change(i, Pose::Standing))?;
        }
        Ok(())
    }
    pub(super) fn end_life(&mut self, i: usize) {
        let p = &self.live[i];
        let Some(id) = p.active() else {
            return;
        };
        self.survival.clinic.forget(p.link);
        if let Some(life) = self.survival.lives.get(&id.owner)
            && life.vitals.overall() > 0.
        {
            // Protocol::left cannot return I/O errors. Fail the next server
            // tick rather than letting a stale body continue to be used.
            match self.commit_lives(self.elapsed, Commit::Depart(i)) {
                Err(err) => {
                    self.survival.failure.get_or_insert(err);
                }
                Ok(()) if self.survival.lives[&id.owner].vitals.overall() <= 0. => {
                    self.script_player_event(id, "OnPlayerDeath");
                    self.death_notice(i, id.owner);
                }
                Ok(()) => (),
            }
        }
        // The disconnect handler observes the final committed body. The
        // admission and its lifetime-bound script projection still exist.
        self.script_player(id, false);
        self.survival.lives.remove(&id.owner);
    }
    pub(super) fn save_lives(&mut self) -> io::Result<()> {
        if let Some(err) = self.survival.failure.take() {
            return Err(err);
        }
        self.commit_lives(self.elapsed, Commit::Save)
    }
    pub(super) fn survival_tick(&mut self, ms: u64) -> io::Result<()> {
        if let Some(err) = self.survival.failure.take() {
            return Err(err);
        }
        self.commit_lives(ms, Commit::Tick)?;
        self.examinations(ms);
        self.send_perk_halos();
        Ok(())
    }
    pub(super) fn drink(&mut self, i: usize, b: &[u8], ms: u64) -> io::Result<bool> {
        let [0, a, b, c, d] = *b else {
            eprintln!("Drink denied: len={} head={:02x?}", b.len(), &b[..b.len().min(8)]);
            return Ok(false);
        };
        let Some(id) = self.live[i].active() else {
            return Ok(false);
        };
        let amount = f32::from_be_bytes([a, b, c, d]);
        if !amount.is_finite() || !(0.0..=1.0).contains(&amount) {
            return Ok(false);
        }
        let life = self.survival.lives.get_mut(&id.owner).ok_or_else(invalid)?;
        if amount == 0. || ms < life.next_drink || life.link != self.live[i].link {
            return Ok(true);
        }
        // Legacy packet 91 has no physical source or receipt. Acknowledge it
        // with the current private stat. Only a water CAS can reduce thirst.
        life.next_drink = ms.saturating_add(500);
        self.live[i].notify(life.vitals.drinking_frame(id.online(), true));
        Ok(true)
    }
    fn commit_lives(&mut self, ms: u64, mode: Commit) -> io::Result<()> {
        let client_woke = matches!(mode, Commit::ClientWoke(_));
        let (only, change, departing, force) = match mode {
            Commit::Tick => (None, None, false, false),
            Commit::Save => (None, None, false, true),
            Commit::Depart(i) => (Some(i), Some(Pose::Standing), true, true),
            Commit::ClientWoke(i) => (Some(i), Some(Pose::Standing), false, true),
            Commit::Change(i, pose) => (Some(i), Some(pose), false, true),
        };
        let mut pending = Vec::new();
        for (index, p) in self.live.iter().enumerate() {
            if only.is_some_and(|i| i != index) {
                continue;
            }
            let Some(id) = p.active() else {
                continue;
            };
            let owner = id.owner;
            if self.survival.lives.get(&owner).is_none_or(|life| life.link != p.link) {
                return Err(invalid());
            }
            self.survival.record_exertion(owner, p, ms)?;
            let life = self.survival.lives.get(&owner).ok_or_else(invalid)?;
            let elapsed = ms.saturating_sub(life.last);
            let scheduled = life.wake_target.is_some_and(|target| self.world.clock.age_seconds() >= target.due);
            // Align ordinary commits across all join times. A busy server
            // should pay one SQLite transaction per second, not per player.
            if life.strike.is_none()
                && !life.force_awake
                && !scheduled
                && change.is_none_or(|pose| pose == life.pose)
                && (!force || life.auto_drink == life.layout.auto_drink)
                && (!force || life.noise == 0.)
                && (elapsed == 0 || !force && life.last / 1000 == ms / 1000)
            {
                continue;
            }
            let mut next = life.vitals.clone();
            let profile = self.world.records[&owner]
                .profile
                .as_ref()
                .ok_or_else(invalid)?;
            let pos = profile.position;
            let indoors = self.world.power.indoors((
                i32::from(pos.x),
                i32::from(pos.y),
                pos.z.floor() as i32,
            ));
            let mut body = profile.body.clone();
            let vehicle = self.fleet.occupied(p.link).is_some();
            let load = inventory::carried_load(
                &self.world,
                owner,
                &body,
                life.layout.max_weight(&body, &next),
            )
            .unwrap_or(0.);
            let wet = elapsed > 0 && life.layout.merge_wetness(&mut body, &mut next);
            let worn = life.clothing.sample_worn(&self.world, owner, life.layout.outfit.1);
            let (base_exposure, nearby) = self
                .survival
                .exposure
                .rate(self, pos.tile(), &life.layout.progress, worn.defense);
            let mut sight = life.sight;
            let threat = Threat {
                room: self.world.power.room_span(pos.tile()).map(|(_, size)| size),
                bleeding: life.layout.bleeding_parts(&body),
                severe_bleeding: life.layout.bleeding_level(&body) == 4,
                wound_level: life.layout.wound_level(&body, life.wound_factor),
                new: sight.observe(self, id.online(), pos.tile(), life.pose.asleep(), elapsed),
            };
            let air = if next.model.is_some() && !vehicle {
                thermal::Air::sample(self, owner, indoors, pos.tile(), load, life.layout.outfit.1)
            } else {
                None
            };
            let (thermal_wake, strained) = next.advance(
                self.survival.rules,
                elapsed,
                Activity {
                    steps: life.steps,
                    sleeping: life.pose.sleeping_for(life.last),
                    seated: life.pose == Pose::Ground,
                    vehicle,
                    clothing: if life.layout.progress.has_trait("desensitized") {
                        0.
                    } else {
                        (worn.clothing + worn.bags).max(0.)
                    },
                    work: life.work.cursor(life.last),
                    threat,
                    load,
                    stress: life.layout.wound_stress(&body)
                        + life.clothing.blood_stress(&self.world, owner, &life.layout),
                    acting: p.timed_work(),
                    combat: life.strike.is_some() || sight.in_combat(),
                },
                life.noise,
                &life.layout,
                indoors,
                nearby,
                air,
                &mut body,
            );
            if elapsed > 0 && air.is_some() && next.garments.is_some() {
                life.layout.project_moisture(&mut body, &next);
            }
            let mut wounds = life.layout.wounds(&mut body, &mut next, elapsed) || strained;
            if let Some(strike) = life.strike {
                strike.apply(&life.layout, &mut body, &mut next);
                wounds = true;
            }
            wounds |= life
                .layout
                .disease(&mut body, &mut next, elapsed, self.survival.rules)?;
            let symptom = if !departing && next.overall() > 0. && elapsed != 0 {
                next.cold.symptom(
                    elapsed,
                    self.survival.rules.minutes,
                    life.layout.progress.has_trait("smoker"),
                    ms >= life.next_symptom,
                    &mut next.recovery.symptoms,
                )?
            } else {
                None
            };
            let mut pose = change.unwrap_or(life.pose);
            if life.strike.is_some()
                || vehicle
                || next.overall() <= 0.
                || matches!(pose, Pose::Sleeping(until) if ms >= until || thermal_wake || life.force_awake || scheduled)
            {
                pose = Pose::Standing;
            }
            if pose.asleep() != life.pose.asleep() {
                life.layout.set_asleep(&mut body, pose.asleep());
            }
            life.layout.set_auto_drink(&mut body, life.auto_drink);
            let (treatment, mut wound_layout) = self.world.recover_parts(
                owner,
                &life.layout,
                &life.clothing,
                &mut body,
                &mut next,
                elapsed,
                life.strike,
                self.survival.rules,
            )?;
            let wounds = wet || wounds || treatment || air.is_some() && elapsed > 0;
            if !next.valid() {
                return Err(invalid());
            }
            let skill_change = self.world.exhausted_fitness(
                owner,
                &mut body,
                &mut next,
                &self.rates,
                life.practice,
            )?;
            let awarded = skill_change.is_some();
            if awarded {
                wound_layout = skill_change;
            }
            if next.garments != life.vitals.garments
                && let Some(garments) = next.garments
            {
                let candidate = garments.save_moisture(&body).ok_or_else(invalid)?;
                // The first drops can add a conditional float. Never evict
                // an existing grant to make space for this passive change.
                if candidate.len() > body.len() && !self.world.profile_fits(owner, &candidate) {
                    next.garments = life.vitals.garments;
                } else {
                    if candidate.len() != body.len() {
                        wound_layout = Some(Layout::parse(&candidate).ok_or_else(invalid)?);
                    }
                    body = candidate;
                }
            }
            // A first active checkpoint covers existing profiles and skills
            // changed while offline. Revisit only on level or trait changes.
            let mut learned_at = life.learned_at;
            let mut discovery = None;
            if self.world.pack.items.has_auto_learn() && next.overall() > 0. && !departing {
                let layout = wound_layout.as_ref().unwrap_or(&life.layout);
                let levels = learning::Levels::of(layout);
                if learned_at != Some(levels) {
                    learned_at = Some(levels);
                    if let Some(proposal) =
                        learning::propose(&self.world.pack.items, &body, layout, id.online())?
                    {
                        if self.world.profile_fits(owner, &proposal.body) {
                            body = proposal.body;
                            wound_layout = Some(proposal.layout);
                            discovery = Some(proposal.frame);
                        } else {
                            learned_at = None;
                        }
                    }
                }
            }
            let mut next_weight = life.next_weight;
            let mut weight = None;
            if self.survival.rules.nutrition && ms >= next_weight && next.overall() > 0. {
                weight = self.world.stage_weight(
                    id,
                    wound_layout.as_ref().unwrap_or(&life.layout),
                    &mut body,
                    next.weight,
                )?;
                next_weight = ms
                    .saturating_add(weight::INTERVAL_MS - (ms - next_weight) % weight::INTERVAL_MS);
            }
            pending.push(Pending {
                learned_at,
                discovery,
                index,
                sight,
                pose,
                awarded,
                wounds,
                wound_layout,
                owner,
                next,
                body,
                weight,
                next_weight,
                symptom,
                corpse_rate: nearby,
                base_exposure,
            });
        }
        if pending.is_empty() {
            return Ok(());
        }
        let mut saves = Vec::with_capacity(pending.len());
        for u in &pending {
            let peer = self.live.get(u.index).ok_or_else(invalid)?;
            let prior = &self.world.records[&u.owner].profile.as_ref().ok_or_else(invalid)?.body;
            saves.push(peer.stage_profile(&self.world, u.owner, prior, &u.body).ok_or_else(invalid)?);
        }
        self.world.clock.checkpoint(self.world.app.store(), saves)?;
        let mut deaths = Vec::new();
        let mut symptoms = Vec::new();
        let mut transitions = Vec::new();
        let mut levels = Vec::new();
        for Pending {
            learned_at,
            discovery,
            index,
            sight,
            pose,
            awarded,
            wounds,
            wound_layout,
            owner,
            next,
            body,
            weight,
            next_weight,
            symptom,
            corpse_rate,
            base_exposure,
        } in pending
        {
            let life = self.survival.lives.get_mut(&owner).unwrap();
            let profile = self
                .world
                .records
                .get_mut(&owner)
                .unwrap()
                .profile
                .as_mut()
                .unwrap();
            let health = next.health != life.vitals.health;
            let dead = next.overall() <= 0.;
            let public_skills = |layout: &Layout| {
                ["Sneak", "Strength", "Fitness"].map(|name| layout.progress.level(name))
            };
            let old_levels = public_skills(&life.layout);
            let stats = dead
                || awarded
                || life.strike.is_some()
                || life.pose != pose
                || ms >= life.next_stats
                || weight.is_some();
            if life.strike.is_some() {
                self.live[index].cancel_workout(!departing && !dead);
            }
            life.strike = None;
            life.sight = sight;
            profile.body = body;
            let profile = self.world.records[&owner].profile.as_ref().unwrap();
            life.vitals = next;
            life.last = life.last.max(ms);
            life.next_weight = next_weight;
            life.learned_at = learned_at;
            if let Some(frame) = discovery {
                self.live[index].notify(frame);
            }
            if let Some(layout) = wound_layout {
                if awarded {
                    life.note_awards(&layout, false);
                }
                life.layout = layout;
            }
            if let Some(change) = weight {
                life.layout = change.layout;
                if !departing {
                    self.live[index].notify(change.frame);
                }
            }
            life.layout.auto_drink = life.auto_drink;
            life.part_history = life.layout.remember_parts(&profile.body);
            life.steps = Steps::default();
            life.work.clear();
            life.practice.committed();
            life.force_awake = false;
            if life.pose != pose {
                life.wake_target = None;
                if !departing && !dead {
                    transitions.push((index, life.pose, pose));
                }
                if pose == Pose::Standing {
                    life.next_rest = ms.saturating_add(1000);
                }
                life.pose = pose;
            }
            life.noise = 0.;
            let maximum = life.layout.max_weight(&profile.body, &life.vitals);
            life.pending_damage |=
                wounds || maximum != life.maximum || life.corpse_rate != corpse_rate;
            life.maximum = maximum;
            life.corpse_rate = corpse_rate;
            life.base_exposure = base_exposure;
            if stats {
                life.next_stats = ms.saturating_add(5000);
            }
            if !departing {
                if awarded {
                    let id = self.live[index].active().unwrap();
                    let mut frame = crate::server::network_frame::PacketKind::PlayerXp.start_packet();
                    frame.extend(id.online().to_be_bytes());
                    frame.extend(&profile.body[life.layout.xp.clone()]);
                    self.live[index].notify(frame);
                    if old_levels != public_skills(&life.layout) {
                        levels.push((index, id));
                    }
                }
                if life.pending_damage && stats {
                    let online = self.live[index].active().unwrap().online();
                    if !dead && let Some(frame) = life.layout.injuries_frame(
                        &self.world, owner, online, &profile.body, &life.vitals, self.climate.surface.channels[1],
                    ) {
                        self.live[index].notify(frame);
                    }
                    self.live[index].notify(life.layout.damage_frame(
                        &profile.body,
                        online,
                        maximum,
                        corpse_rate,
                    ));
                    life.pending_damage = false;
                }
                life.frames(&profile.body, &mut self.live[index], stats, health);
                let online = self.live[index].active().unwrap().online();
                if let Some(frame) = life.moisture.update(ms, online, life.vitals.garments) {
                    self.live[index].notify(frame);
                }
                if dead {
                    deaths.push(index);
                } else if let Some(event) = symptom {
                    let delay = life.vitals.recovery.symptoms.timers[6];
                    life.next_symptom = ms.saturating_add(100 * u64::from(delay));
                    life.active_symptom = event.active_code(false);
                    symptoms.push((index, event));
                }
            }
        }
        for (index, id) in levels {
            if let Some(frame) = self.survival.perks(id) {
                self.broadcast(index, &frame);
            }
        }
        for (index, old, new) in transitions {
            self.publish_pose(index, old, new, client_woke);
        }
        for index in deaths {
            // Retire authority immediately, but allow the last committed
            // health notification to drain before closing the transport.
            let id = self.live[index].active().ok_or_else(invalid)?;
            self.script_player_event(id, "OnPlayerDeath");
            self.death_notice(index, id.owner);
            self.release(index);
            let p = &mut self.live[index];
            p.cancel_transfer(false);
            p.cancel_action(false);
            p.phase = Phase::Closing(ms.saturating_add(1500));
        }
        for (index, symptom) in symptoms {
            self.emit_symptom(index, symptom, ms)?;
        }
        Ok(())
    }
}
