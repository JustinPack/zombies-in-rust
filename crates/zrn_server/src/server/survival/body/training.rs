//! One exercise repetition changes regularity, delayed stiffness, endurance
//! and XP together. The five saved tables remain part of the player body.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server) enum Exercise {
    Squats,
    Pushups,
    Situp,
    Burpees,
}
impl Exercise {
    pub(in crate::server) fn parse(name: &[u8]) -> Option<Self> {
        match name {
            b"squats" => Some(Self::Squats),
            b"pushups" => Some(Self::Pushups),
            b"situp" => Some(Self::Situp),
            b"burpees" => Some(Self::Burpees),
            _ => None,
        }
    }
    pub(in crate::server) fn key(self) -> &'static str {
        match self {
            Self::Squats => "squats",
            Self::Pushups => "pushups",
            Self::Situp => "situp",
            Self::Burpees => "burpees",
        }
    }
    pub(in crate::server) fn period(self) -> u64 {
        match self {
            Self::Squats => 3000,
            Self::Pushups | Self::Situp => 1300,
            Self::Burpees => 2400,
        }
    }
    pub(in crate::server) fn parts(self) -> &'static str {
        match self {
            Self::Squats => "legs",
            Self::Pushups => "arms,chest",
            Self::Situp => "abs",
            Self::Burpees => "legs,arms,chest",
        }
    }
    pub(in crate::server) fn scale(self) -> f64 {
        if self == Self::Burpees { 0.8 } else { 1. }
    }
    fn cost(self) -> f32 {
        if self == Self::Burpees { 1.3 } else { 1. }
    }
    fn awards(self) -> [u8; 2] {
        // GameServer.addXp takes integer points after scaling each skill.
        // The level bonus uses integer division and is zero through level 10.
        let mut amounts = [0., 0.];
        for part in self.parts().split(',') {
            match part {
                "arms" => amounts[0] += 4.,
                "chest" => amounts[0] += 2.,
                "legs" => amounts[1] += 4.,
                "abs" => amounts[1] += 2.,
                _ => unreachable!(),
            }
        }
        amounts.map(|n| (n * self.scale()) as u8)
    }
}

// Preserve saved order and untouched keys, including entries for exercise
// definitions outside this server's supported action set.
#[derive(Clone)]
struct Entries<T>(Vec<(String, T)>);
impl<T: Copy + Default> Entries<T> {
    fn read(b: &mut &[u8], mut value: impl FnMut(&mut &[u8]) -> Option<T>) -> Option<Self> {
        let count = stock::int(b)?;
        if count > 4096 {
            return None;
        }
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for _ in 0..count {
            let key = std::str::from_utf8(stock::text(b, 128)?).ok()?;
            if !seen.insert(key) {
                return None;
            }
            items.push((key.to_owned(), value(b)?));
        }
        Some(Self(items))
    }
    fn write(&self, out: &mut Vec<u8>, value: impl Fn(T, &mut Vec<u8>)) {
        out.extend((self.0.len() as u32).to_be_bytes());
        for (key, v) in &self.0 {
            stock::utf(out, key.as_bytes());
            value(*v, out);
        }
    }
    fn get(&self, key: &str) -> Option<T> {
        self.0.iter().find(|(k, _)| k == key).map(|v| v.1)
    }
    fn set(&mut self, key: &str, value: T) {
        if let Some((_, v)) = self.0.iter_mut().find(|(k, _)| k == key) {
            *v = value;
        } else {
            self.0.push((key.to_owned(), value));
        }
    }
    fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
}

#[derive(Clone)]
pub(super) struct Training {
    strain: Entries<f32>,
    timers: Entries<u32>,
    regularity: Entries<f32>,
    active: Entries<()>,
    last: Entries<i64>,
}
impl Training {
    // Consume the exact five maps during admission. The first workout or
    // calendar boundary must never be the first time we decode this data.
    pub(super) fn load_fitness(b: &mut &[u8]) -> Option<Self> {
        let float = |b: &mut &[u8]| {
            let value = f32::from_bits(stock::int(b)?);
            value.is_finite().then_some(value)
        };
        Some(Self {
            strain: Entries::read(b, float)?,
            timers: Entries::read(b, stock::int)?,
            regularity: Entries::read(b, float)?,
            active: Entries::read(b, |_| Some(()))?,
            last: Entries::read(b, |b| {
                let (n, rest) = b.split_at_checked(8)?;
                *b = rest;
                Some(i64::from_be_bytes(n.try_into().ok()?))
            })?,
        })
    }
    pub(super) fn ongoing(&self) -> bool {
        !self.active.0.is_empty()
    }
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.strain
            .write(&mut out, |v, b| b.extend(v.to_be_bytes()));
        self.timers
            .write(&mut out, |v, b| b.extend(v.to_be_bytes()));
        self.regularity
            .write(&mut out, |v, b| b.extend(v.to_be_bytes()));
        self.active.write(&mut out, |_, _| ());
        self.last.write(&mut out, |v, b| b.extend(v.to_be_bytes()));
        out
    }
    fn regularity(&mut self, exercise: Exercise, fitness: u8) -> f32 {
        let key = exercise.key();
        let growth = regularity_gain(fitness);
        let value = (self.regularity.get(key).unwrap_or(0.) + growth).clamp(0., 100.);
        self.regularity.set(key, value);
        value
    }
    fn repeat(&mut self, exercise: Exercise, level: u8, v: &mut Vitals, load: f32, now: i64) {
        let reg = self.regularity(exercise, level);
        let heavy = if load >= 1.5 { 2. } else { 1. };
        let tired = if v.stats[4] > 0.8 { 2. } else { 1. };
        let log_base = f64::from(reg / 50. + 50.);
        let endurance = (f64::from(0.015f32) * (log_base.ln() / 51f64.ln())) as f32;
        v.stats[3] = (v.stats[3] - endurance * exercise.cost() * heavy).max(0.);
        let increment = 0.5 * (120. - reg) / 170. * exercise.cost() * tired;
        for key in exercise.parts().split(',') {
            if self.timers.get(key).is_none() && self.active.get(key).is_none() {
                self.timers.set(key, 72);
            }
            let next = self.strain.get(key).unwrap_or(0.) + increment;
            self.strain.set(key, next.min(150.));
        }
        self.last.set(exercise.key(), now);
    }
    fn decay(&mut self, bucket: i64, prior: i64) {
        for (key, value) in &mut self.regularity.0 {
            if Exercise::parse(key.as_bytes()).is_some()
                && let Some(last) = self.last.get(key)
            {
                let grace = last.div_euclid(600_000).saturating_add(144);
                let count = (bucket - prior.max(grace)).max(0);
                *value -= 0.002 * count as f32;
            }
        }
    }
    fn stiffness(&mut self, layout: &Layout, body: &mut [u8], count: u32) -> bool {
        let mut changed = false;
        for (key, indices) in [
            ("arms", 2..6),
            ("legs", 11..15),
            ("chest", 6..7),
            ("abs", 7..8),
        ] {
            let mut ticks = count;
            if let Some(timer) = self.timers.get(key) {
                // A saved timer is signed. Non-positive values become due
                // at the first update, while unknown map keys stay verbatim.
                let timer = (timer as i32).max(1) as u32;
                if timer > count {
                    self.timers.set(key, timer - count);
                    continue;
                }
                self.timers.remove(key);
                self.active.set(key, ());
                // The first increase is due on the same ten-minute update
                // that expires the twelve-hour delay.
                ticks = count.saturating_sub(timer.saturating_sub(1));
            }
            if self.active.get(key).is_none() {
                continue;
            }
            let Some(remaining) = self.strain.get(key) else {
                continue;
            };
            let earned = ticks.min(remaining.ceil().max(1.) as u32);
            for p in &layout.parts[indices] {
                let n = (p.value(body, 41) + 2.5 * earned as f32).clamp(0., 100.);
                put(body, p.offset(41).unwrap(), n);
            }
            changed |= earned != 0;
            if remaining <= earned as f32 {
                self.strain.remove(key);
                self.active.remove(key);
            } else {
                self.strain.set(key, remaining - earned as f32);
            }
        }
        changed
    }
}

pub(in crate::server) fn regularity_gain(fitness: u8) -> f32 {
    let factor = 4f32 + f32::from(fitness) / 5.;
    (f64::from(0.08f32) * (5f64.ln() / f64::from(factor).ln())) as f32
}

// These edits affect the five saved exercise maps only. The action
// scheduler remains the owner of repetitions, clocks and XP.
impl Layout {
    pub(in crate::server::survival) fn edit_training(
        &self,
        reset: bool,
        removed: Vec<String>,
        regularity: Option<Vec<(String, f32)>>,
    ) -> Option<Vec<u8>> {
        let valid = |key: &str| !key.is_empty() && key.len() <= 128
            && !key.chars().any(char::is_control);
        let mut state = self.training.clone();
        if reset {
            state.strain.0.clear();
            state.timers.0.clear();
            state.regularity.0.clear();
        }
        for key in removed {
            if !valid(&key) {
                return None;
            }
            state.strain.remove(&key);
            state.timers.remove(&key);
        }
        if let Some(practice) = regularity {
            let mut unique = HashSet::new();
            if practice.len() > 4096 || practice.iter().any(|(key, value)| {
                !valid(key) || !value.is_finite() || *value > 100.
                    || !unique.insert(key.as_str())
            }) {
                return None;
            }
            state.regularity = Entries(practice);
        }
        let fields = state.encode();
        (fields.len() <= 8192).then_some(fields)
    }
}

pub(in crate::server) struct FitnessView<'a> {
    pub ongoing: bool,
    pub active: Vec<&'a str>,
    pub last: Vec<(&'a str, i64)>,
    pub timers: Vec<(&'a str, i32)>,
    pub strain: Vec<(&'a str, f32)>,
    pub regularity: Vec<(&'a str, f32)>,
}

impl Simulation {
    pub(in crate::server) fn fitness_view(&self, owner: OwnerId) -> Option<FitnessView<'_>> {
        let state = &self.lives.get(&owner)?.layout.training;
        fn values(entries: &Entries<f32>) -> Vec<(&str, f32)> {
            entries
                .0
                .iter()
                .map(|(name, n)| (name.as_str(), *n))
                .collect()
        }
        Some(FitnessView {
            ongoing: state.ongoing(),
            active: state.active.0.iter().map(|(key, _)| key.as_str()).collect(),
            last: state.last.0.iter().map(|(key, stamp)| (key.as_str(), *stamp)).collect(),
            timers: state
                .timers
                .0
                .iter()
                .map(|(name, n)| (name.as_str(), *n as i32))
                .collect(),
            strain: values(&state.strain),
            regularity: values(&state.regularity),
        })
    }

    pub(in crate::server) fn exercise_speed(&self, owner: OwnerId) -> Option<(f32, bool)> {
        let life = self.lives.get(&owner)?;
        let level = f32::from(life.layout.progress.level("Fitness"));
        let endurance = life.vitals.stats[3];
        let mood = [0.75, 0.5, 0.25, 0.1]
            .into_iter()
            .filter(|&v| endurance <= v)
            .count();
        let speed = (level / 5. / 1.1 - mood as f32 / 20.).min(1.5);
        Some(if speed < 0.85 {
            (1., true)
        } else {
            (speed, false)
        })
    }
}
impl Host<'_> {
    pub(in crate::server) fn exercise_time(&self, i: usize, minutes: u8) -> Option<(u64, u64)> {
        let peer = &self.live[i];
        let id = peer.active()?;
        let life = self.survival.lives.get(&id.owner)?;
        if life.link != peer.link
            || life.pose != Pose::Standing
            || life.strike.is_some()
            || life.vitals.overall() <= 0.
            || life.vitals.stats[3] <= 0.25
        {
            return None;
        }
        let body = &self.world.records[&id.owner].profile.as_ref()?.body;
        let declared = self.survival.treatment_time(id, body, 100_000_000)?;
        let duration = (self.survival.rules.minutes * f64::from(minutes) * 60_000. / 1440.) as u64;
        Some((declared, duration))
    }
    pub(in crate::server) fn train(
        &mut self,
        i: usize,
        exercise: Option<Exercise>,
        prior: i64,
        now: i64,
    ) -> io::Result<bool> {
        let peer = &mut self.live[i];
        let id = peer.active().ok_or_else(invalid)?;
        let life = self.survival.lives.get_mut(&id.owner).ok_or_else(invalid)?;
        if life.link != peer.link || life.vitals.overall() <= 0. {
            return Ok(false);
        }
        let world = &mut self.world;
        let profile = world.records[&id.owner]
            .profile
            .as_ref()
            .ok_or_else(invalid)?;
        let layout = &life.layout;
        let original = &profile.body[layout.fitness.clone()];
        let mut state = layout.training.clone();
        let mut body = profile.body.clone();
        let mut next = life.vitals.clone();
        let current = now.div_euclid(600_000);
        let mut changed = false;
        if current > prior {
            state.decay(current, prior);
            changed = state.stiffness(
                layout,
                &mut body,
                (current - prior).min(i64::from(u32::MAX)) as u32,
            );
        }
        if let Some(exercise) = exercise {
            if next.stats[3] <= 0.25 || life.strike.is_some() || life.pose != Pose::Standing {
                return Ok(false);
            }
            let load =
                inventory::carried_load(world, id.owner, &body, layout.max_weight(&body, &next))
                    .unwrap_or(0.);
            state.repeat(
                exercise,
                layout.progress.level("Fitness"),
                &mut next,
                load,
                now,
            );
            layout.project(&mut body, &next);
        }
        let fields = state.encode();
        let fitness_changed = fields != original;
        if fitness_changed {
            body.splice(layout.fitness.clone(), fields.iter().copied());
        }
        // Mechanics precedes the training tables. Remove expired entries
        // after updating fitness to keep both original ranges valid.
        if current > prior {
            layout.mechanics.expire(&mut body, now);
        }
        let mut xp_changed = false;
        if let Some(exercise) = exercise {
            if body.len() > 65000 || fields.len() > 8192 {
                return Ok(false);
            }
            body = progression::exercise_xp(&body, exercise.awards(), &self.rates)?;
            xp_changed = true;
        } else if current > prior {
            let count = u32::try_from(current - prior)
                .ok()
                .filter(|n| *n <= 144)
                .ok_or_else(invalid)?;
            let mut candidate = body.clone();
            let loss = progression::inactivity::ten_minutes(&mut candidate, count, &self.rates)?;
            // A legacy profile may have no room for the first timer table.
            // Keep its training state and defer timers without evicting gear.
            if world.profile_fits(id.owner, &candidate) {
                body = candidate;
                xp_changed = loss;
            }
        }
        if body == profile.body {
            return Ok(true);
        }
        if !world.profile_fits(id.owner, &body) {
            return Ok(false);
        }
        let (layout, mut vitals) = load(&body)?;
        vitals.keep_precision(&life.vitals);
        let mut frames = Vec::new();
        if fitness_changed && fields.len() <= 8192 {
            let mut f = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
            f.extend(id.online().to_be_bytes());
            f.push(32);
            f.extend(fields);
            frames.push(f);
        }
        if xp_changed {
            let mut stats = crate::server::network_frame::PacketKind::SyncPlayerStats.start_packet();
            stats.extend(id.online().to_be_bytes());
            stats.extend(((1u32 << 3) | (1u32 << 5)).to_be_bytes());
            stats.extend(vitals.stats[3].to_be_bytes());
            stats.extend(vitals.stats[5].to_be_bytes());
            frames.push(stats);
            let mut xp = crate::server::network_frame::PacketKind::PlayerXp.start_packet();
            xp.extend(id.online().to_be_bytes());
            xp.extend(&body[layout.xp.clone()]);
            frames.push(xp);
        }
        let perks = xp_changed
            && ["Fitness", "Strength"]
                .into_iter()
                .any(|key| layout.progress.level(key) != life.layout.progress.level(key));
        let update = peer.stage_profile(world, id.owner, &profile.body, &body)
            .ok_or_else(invalid)?;
        world.clock.checkpoint(world.app.store(), [update])?;
        world
            .records
            .get_mut(&id.owner)
            .unwrap()
            .profile
            .as_mut()
            .unwrap()
            .body = body;
        life.vitals = vitals;
        if xp_changed {
            life.note_awards(&layout, false);
        }
        life.layout = layout;
        life.pending_damage |= changed;
        for frame in frames {
            peer.notify(frame);
        }
        if perks && let Some(frame) = self.survival.perks(id) {
            self.broadcast(i, &frame);
        }
        Ok(true)
    }
}
