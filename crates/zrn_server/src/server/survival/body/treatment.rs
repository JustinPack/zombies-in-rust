//! Health-panel actions reference a server-owned BodyPart. A timed action
//! never carries the part's contents, a pain value or a skill level.
use super::*;
use inventory::Care;

pub(super) const PAIN_WEIGHT: [f32; PARTS] = [
    0.5, 0.5, 0.6, 0.6, 0.6, 0.6, 0.7, 0.78, 0.8, 0.8, 0.7, 0.7, 0.7, 0.6, 0.6, 0.5, 0.5,
];

fn draw() -> io::Result<f64> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 4];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("first aid random source"))?;
    Ok(f64::from(u32::from_be_bytes(bytes)) / 4294967296.)
}

impl Part {
    pub(super) fn offset(&self, tag: u8) -> Option<usize> {
        self.fields
            .iter()
            .find(|f| f.tag == tag)
            .map(|f| f.range.start)
    }
    pub(super) fn value(&self, body: &[u8], tag: u8) -> f32 {
        self.offset(tag).map_or(0., |at| number(body, at))
    }
    pub(super) fn injury(&self, body: &[u8]) -> bool {
        Self::has_injury(|tag| self.value(body, tag), |tag| self.enabled(body, tag))
    }
    pub(super) fn has_injury(value: impl Fn(u8) -> f32, flag: impl Fn(u8) -> bool) -> bool {
        [3, 7, 9, 4, 31]
            .into_iter()
            .any(flag)
            || [14, 13, 40, 28, 32]
                .into_iter()
                .any(|tag| value(tag) > 0.)
    }
    fn exposed(&self, body: &[u8]) -> bool {
        !self.enabled(body, 2)
            && (self.injury(body) || self.enabled(body, 8) || self.value(body, 30) > 0.)
    }
    pub(super) fn pain(&self, body: &[u8], rules: Rules) -> f32 {
        Self::injury_pain(
            |tag| self.value(body, tag),
            |tag| self.enabled(body, tag),
            rules.severity,
        )
    }
    pub(super) fn injury_pain(
        value: impl Fn(u8) -> f32,
        flag: impl Fn(u8) -> bool,
        severity: f32,
    ) -> f32 {
        let positive = |tag| value(tag).max(0.);
        let dressed = flag(2);
        let mut pain = positive(13) * 1.7 + positive(40) * 2.5 + positive(19) * 3.7;
        if positive(14) > 0. {
            pain += if dressed { 30. } else { 50. };
        }
        let stitch = positive(21);
        if stitch > 0. && stitch < 35. {
            pain += (35. - stitch) / if dressed { 2. } else { 1. };
        }
        pain += positive(28) / if positive(30) > 0. { 2. } else { 1. };
        if flag(31) {
            pain += 50.;
        }
        if flag(20) {
            pain += 10.;
        }
        pain += positive(32);
        if dressed {
            pain /= 1.5;
        }
        let severity = if severity < 1. { 0.7 } else if severity > 1. { 1.3 } else { 1. };
        (pain + positive(16) + value(23) + value(41) / 3.5) * severity
    }
    fn disinfect(&self, body: &mut [u8], level: u8, power: f32) -> Option<()> {
        if !self.exposed(body) || power != 4. {
            return None;
        }
        let alcohol = self.value(body, 22) + power;
        let pain = self.value(body, 23) + (power * 13. - f32::from(level) * 0.5);
        if !alcohol.is_finite() || !pain.is_finite() {
            return None;
        }
        put(body, self.offset(22)?, alcohol);
        put(body, self.offset(23)?, pain);
        Some(())
    }
    fn disinfection_frame(&self, body: &[u8], online: i16, part: u8) -> Option<Vec<u8>> {
        self.part_sync(body, online, part, 0x0060_8200)
    }
    fn wear(&self, body: &mut [u8], amount: f32) {
        if let Some(life) = self.offset(12)
            && amount > 0.
        {
            let left = (number(body, life) - amount).max(0.);
            put(body, life, left);
            if left == 0. {
                body[self.offset(25).unwrap()] = 1;
            }
        }
    }
    // Existing injuries only. The status bits an exam displays are hidden
    // under a dressing, so progression uses the underlying clocks instead.
    pub(super) fn ongoing(&self, body: &mut [u8], health: &mut f32, dt: f32, scale: f32) -> bool {
        if dt <= 0. {
            return false;
        }
        let at = |tag| self.offset(tag).unwrap();
        let dressed = self.enabled(body, 2);
        let mut harm = 0.;
        let mut wear = 0.;
        let mut changed = false;
        let fracture = self.value(body, 28);
        if fracture > 0. && !self.enabled(body, 29) {
            harm += 3.125 * dt.min(fracture / 0.000005);
        }
        for (timer, open_rate, covered_rate, herb_rate, wear_rate) in [
            (14, 0.000005, 0.0001, 0., 0.0001),
            (40, 0.000001, 0.00005, 0.00005, 0.00001),
            (19, 0.000002, 0.00002, 0.000007, 0.0001),
        ] {
            let old = self.value(body, timer);
            if old <= 0. {
                continue;
            }
            changed = true;
            let rate = if dressed { covered_rate } else { open_rate };
            let minimum = if timer == 19 && (!dressed || self.enabled(body, 20)) {
                3.
            } else {
                0.
            };
            let mut period = if minimum > 0. { dt } else { dt.min(old / rate) };
            let mut herb = 0.;
            if dressed && herb_rate > 0. {
                let plantain = self.value(body, 36);
                herb = period.min(plantain.max(0.) / 0.0008);
                if minimum == 0. {
                    herb = herb.min(old / (rate + herb_rate));
                    period = period.min(herb + (old - herb * (rate + herb_rate)).max(0.) / rate);
                }
                if herb > 0. {
                    put(body, at(36), (plantain - 0.0008 * herb).max(0.));
                }
            }
            let left = (old - dt * rate - herb * herb_rate).max(minimum);
            put(body, at(timer), left);
            if timer == 40 {
                // Both slots appear on the wire, but only the last one is
                // retained by the stock v251 loader.
                put(body, self.cut_copy, left);
            }
            wear += wear_rate * period;
            harm += period
                * match timer {
                    14 if !dressed => 2.1875,
                    40 if !dressed => 1.875,
                    19 if !self.enabled(body, 8) => {
                        if dressed {
                            1.5625
                        } else {
                            3.125
                        }
                    }
                    _ => 0.,
                };
            if left == 0. {
                let flag = match timer {
                    14 => 3,
                    40 => 39,
                    _ => 9,
                };
                body[at(flag)] = 0;
                if timer != 14 {
                    body[at(25)] = 1;
                    body[at(26)] = 1;
                }
                if timer == 40 {
                    put(body, at(18), 0.);
                    body[at(4)] = 0;
                    for tag in [36, 37, 38] {
                        put(body, at(tag), 0.);
                    }
                }
            }
        }
        let stitch = self.value(body, 21);
        if stitch > 0. && stitch < 50. {
            changed = true;
            let rate = if dressed { 0.0005 } else { 0.0002 };
            let advanced = (stitch + dt * rate).min(50.);
            put(body, at(21), advanced);
            if advanced > 30. {
                body[at(26)] = 1;
            }
            wear += 0.0001 * dt.min((50. - stitch) / rate);
        }
        self.wear(body, wear);
        *health = (*health - harm * scale).max(0.);
        changed || harm > 0.
    }
    fn infection_roll(&self, body: &[u8], elapsed: u64, stains: i32) -> io::Result<bool> {
        if self.enabled(body, 10)
            || ![19, 13, 40, 21]
                .into_iter()
                .any(|tag| self.value(body, tag) > 0.)
        {
            return Ok(false);
        }
        let mut chance: i32 = if !self.enabled(body, 2) {
            30000
        } else if self.value(body, 12) <= 0. {
            5000
        } else {
            40000
        };
        for (tag, penalty) in [(13, 20000), (40, 25000), (19, 30000)] {
            if self.value(body, tag) > 0. {
                chance -= penalty;
            }
        }
        if self.enabled(body, 20) {
            chance -= 24000;
        }
        if self.value(body, 32) > 0. {
            chance -= if self.enabled(body, 33) { 30000 } else { 23000 };
        }
        // Rand.AdjustForFramerate on a dedicated server divides by three.
        // Combine the 100 ms chances so checkpoints don't add extra rolls.
        let denominator = f64::from(crate::server::inventory::adjusted_chance((chance - stains).max(5000)));
        let mut miss = (1. - 1. / denominator).powf(elapsed as f64 / 100.);
        let stitch = self.value(body, 21);
        if stitch > 0. && stitch < 50. {
            let chance = if self.enabled(body, 2) { 80000 } else { 20000 };
            miss *= (1. - 1. / f64::from(crate::server::inventory::adjusted_chance(chance)))
                .powf(elapsed as f64 / 100.);
        }
        Ok(draw()? >= miss)
    }
    fn treatment_tick(
        &self,
        body: &mut [u8],
        elapsed: u64,
        bitten: bool,
        stains: i32,
        treatment: &mut f32,
        resize: &mut Vec<(Range<usize>, Vec<u8>)>,
    ) -> io::Result<bool> {
        let dt = elapsed as f32 * 0.048;
        let mut changed = false;
        let fracture = self.value(body, 28);
        if fracture > 0. {
            let support = self.value(body, 30);
            let rate = if support > 0. {
                0.00005 * support
            } else {
                0.000005
            };
            let comfrey = self.value(body, 37);
            let active = dt.min(comfrey.max(0.) / 0.0005);
            let remaining = (fracture - dt * rate - active * 0.000005).max(0.);
            put(body, self.offset(28).unwrap(), remaining);
            if active > 0. {
                put(
                    body,
                    self.offset(37).unwrap(),
                    (comfrey - active * 0.0005).max(0.),
                );
            }
            if remaining == 0. {
                body[self.offset(27).unwrap()] = 1;
                for tag in [36, 37, 38] {
                    put(body, self.offset(tag).unwrap(), 0.);
                }
            }
            changed = true;
        }
        let pain = self.value(body, 23);
        if pain > 0. {
            put(body, self.offset(23).unwrap(), (pain - 0.005 * dt).max(0.));
            changed = true;
        }
        let alcohol = self.value(body, 22);
        let used = alcohol.max(0.).min(0.0002 * dt);
        if used > 0. {
            put(body, self.offset(22).unwrap(), alcohol - used);
            changed = true;
        }
        let at = self.offset(17).unwrap();
        if self.enabled(body, 17) {
            let rate = if self.enabled(body, 10) {
                0.0002
            } else if self.enabled(body, 20) {
                0.0001
            } else {
                0.00001
            };
            let old = self.value(body, 16);
            let garlic = self.value(body, 38);
            let herbal = dt.min(garlic.max(0.) / 0.0008);
            if herbal > 0. {
                put(
                    body,
                    self.offset(38).unwrap(),
                    (garlic - herbal * 0.0008).max(0.),
                );
            }
            let systemic = (*treatment).max(0.).min(0.0002 * dt);
            *treatment -= systemic;
            let mut level = old - used - systemic - 0.0002 * herbal;
            if used == 0. && systemic == 0. && herbal == 0. || level > 0. {
                let covered = (used.max(systemic) / 0.0002).max(herbal);
                level += rate * (dt - covered).max(0.);
            }
            let active = [32, 28, 19, 13, 14, 40, 21]
                .into_iter()
                .any(|tag| self.value(body, tag) > 0.);
            if !active || level <= 0. {
                resize.push((at..at + 5, vec![0]));
            } else {
                put(body, self.offset(16).unwrap(), level.min(10.));
                self.wear(body, dt * 0.0002);
            }
            changed = true;
        } else if bitten || self.infection_roll(body, elapsed, stains)? {
            // Loading a zero infection level immediately clears the flag.
            // Include the first nominal update in the newly committed field.
            let rate = if self.enabled(body, 10) {
                0.0002
            } else if self.enabled(body, 20) {
                0.0001
            } else {
                0.00001
            };
            let mut field = vec![1];
            field.extend((rate * dt.clamp(0.048, 4.8)).to_be_bytes());
            resize.push((at..at + 1, field));
            changed = true;
        }
        Ok(changed)
    }
}

impl WorldHost<'_> {
    // Damage save data has a conditional float immediately after each
    // infected-wound bit. Splice from the end after every fixed-width write
    // and reparse before staging an XP or weight change in the same tick.
    pub(in crate::server::survival) fn recover_parts(
        &self,
        owner: OwnerId,
        layout: &Layout,
        clothing: &ClothingEffects,
        body: &mut Vec<u8>,
        next: &mut Vitals,
        elapsed: u64,
        strike: Option<Strike>,
        rules: Rules,
    ) -> io::Result<(bool, Option<Layout>)> {
        let mut resize = Vec::new();
        let mut changed = false;
        if (elapsed > 0 || strike.is_some()) && next.overall() > 0. {
            let mut total = 0.;
            for (index, (part, weight)) in layout.parts.iter().zip(PAIN_WEIGHT).enumerate() {
                total += part.pain(body, rules) * weight;
                let bitten = strike.is_some_and(|s| s.bit(index));
                let stains = clothing.stain_penalty(index, layout.outfit.1);
                changed |= part.treatment_tick(
                    body, elapsed, bitten, stains, &mut next.reduce_infection, &mut resize,
                )?;
            }
            changed |= layout.reduce_fever(body, next, elapsed);
            if next.medication[4] <= 0. {
                let pain = next.stats[PAIN];
                let target = (total - next.pain_reduction).max(0.);
                next.stats[PAIN] = if target <= pain {
                    target
                } else {
                    (target - (target - pain) * 0.998f32.powf(elapsed as f32 / 100.))
                        .clamp(0., 100.)
                };
            }
            if let Some(strike) = strike {
                next.stats[PAIN] = (next.stats[PAIN] + strike.pain(&next.recovery)).min(100.);
            }
        }
        layout.project(body, next);
        if resize.is_empty() {
            return Ok((changed, None));
        }
        let mut revised = body.clone();
        for (range, value) in resize.iter().rev() {
            revised.splice(range.clone(), value.iter().copied());
        }
        if revised.len() > body.len() && !self.profile_fits(owner, &revised) {
            // Do not sacrifice existing inventory to make room for a new
            // conditional field. Removals always fit and still take effect.
            revised.clone_from(body);
            for (range, value) in resize.into_iter().rev().filter(|(_, v)| v.len() == 1) {
                revised.splice(range, value);
            }
            if revised.len() == body.len() {
                return Ok((changed, None));
            }
        }
        let updated = Layout::parse(&revised).ok_or_else(invalid)?;
        *body = revised;
        Ok((changed, Some(updated)))
    }
}

pub(in crate::server) struct MedicalUse {
    changed: Option<(OwnerId, Vitals)>,
    stats: Option<Vec<u8>>,
}
impl MedicalUse {
    pub(in crate::server) fn publish_use(self, simulation: &mut Simulation) -> Option<Vec<u8>> {
        if let Some((owner, vitals)) = self.changed {
            simulation.lives.get_mut(&owner).unwrap().vitals = vitals;
        }
        self.stats
    }
}
impl Simulation {
    pub(in crate::server) fn treatment_level(&self, id: Identity, link: Connection) -> Option<u8> {
        let life = self.lives.get(&id.owner)?;
        (life.link == link
            && !life.pose.asleep()
            && life.vitals.overall() > 0.
            && life.strike.is_none())
            .then(|| life.layout.progress.level("Doctor"))
    }
    pub(in crate::server) fn treatment_time(
        &self,
        doctor: Identity,
        body: &[u8],
        base: u64,
    ) -> Option<u64> {
        let life = self.lives.get(&doctor.owner)?;
        let hands: f32 = life.layout.parts[..4].iter().map(|p| p.pain(body, self.rules)).sum();
        let adjusted =
            self.meal_duration(doctor.owner, base)? as f64 * (1. + f64::from(hands) / 300.);
        (adjusted.is_finite() && adjusted > 0. && adjusted < u64::MAX.saturating_sub(60_000) as f64)
            .then_some(adjusted as u64)
    }
    pub(in crate::server) fn can_treat(
        &self,
        id: Identity,
        part: u8,
        body: &[u8],
        care: Care,
    ) -> bool {
        self.lives
            .get(&id.owner)
            .and_then(|life| life.layout.parts.get(usize::from(part)))
            .is_some_and(|p| match care {
                Care::Remove => p.enabled(body, 2),
                Care::Wash => p.exposed(body) && p.enabled(body, 33) && p.value(body, 32) > 0.,
                Care::Poultice(_) => {
                    p.exposed(body) && [36, 37, 38].into_iter().all(|tag| p.value(body, tag) == 0.)
                }
                _ => p.exposed(body),
            })
    }
    pub(in crate::server) fn prepare_disinfection(
        &self,
        patient: Identity,
        index: u8,
        body: &mut [u8],
        level: u8,
        power: f32,
    ) -> Option<(Vec<u8>, MedicalUse)> {
        let part = self
            .lives
            .get(&patient.owner)?
            .layout
            .parts
            .get(usize::from(index))?;
        // Both values have unconditional, fixed-width slots. The current
        // layout and Vitals therefore remain valid after this character CAS.
        part.disinfect(body, level, power)?;
        Some((
            part.disinfection_frame(body, patient.online(), index)?,
            MedicalUse { changed: None, stats: None },
        ))
    }
    pub(in crate::server) fn prepare_pill(
        &self,
        patient: Identity,
        body: &mut [u8],
        name: &str,
        vitamins: Option<[f32; 2]>,
    ) -> Option<(Vec<u8>, MedicalUse)> {
        let life = self.lives.get(&patient.owner)?;
        let mut vitals = life.vitals.clone();
        vitals.take_pill(name, vitamins)?;
        if !vitals.valid() {
            return None;
        }
        life.layout.project(body, &vitals);
        Some((
            vitals.effects_frame(patient.online()),
            MedicalUse {
                changed: Some((patient.owner, vitals)),
                stats: vitamins.map(|_| life.layout.stats_frame(body, patient.online())),
            },
        ))
    }
}

impl Part {
    fn dressing_type<'a>(&self, body: &'a [u8]) -> Option<&'a str> {
        let field = self.fields.iter().find(|field| field.tag == 24)?;
        let mut input = &body[field.range.clone()];
        std::str::from_utf8(stock::text(&mut input, 128)?).ok()
    }
    fn set_dressing(&self, body: &mut Vec<u8>, kind: &str, life: Option<f32>) -> Option<()> {
        let tag = |t| self.offset(t);
        let name = self
            .fields
            .iter()
            .find(|field| field.tag == 24)?
            .range
            .clone();
        let at = tag(17)?;
        let mut text = Vec::new();
        if let Some(life) = life {
            if self.enabled(body, 2) || !self.dressing_type(body)?.is_empty() || kind.len() > 128 {
                return None;
            }
            body[tag(2)?] = 1;
            for t in [3, 4, 7, 8, 9, 25, 39] {
                body[tag(t)?] = 0;
            }
            stock::utf(&mut text, kind.as_bytes());
            body.splice(name, text);
            body.splice(at..at, life.to_be_bytes());
        } else {
            if !self.enabled(body, 2) || self.dressing_type(body)? != kind {
                return None;
            }
            body[tag(2)?] = 0;
            for (flag, timer) in [(3, 14), (4, 18), (7, 13), (8, 21), (9, 19), (39, 40)] {
                if self.value(body, timer) > 0. {
                    body[tag(flag)?] = 1;
                }
            }
            for t in [36, 37, 38] {
                put(body, tag(t)?, 0.);
            }
            stock::utf(&mut text, b"");
            body.splice(name, text);
            body.drain(tag(12)?..at);
        }
        Some(())
    }
    fn clean_burn(&self, body: &mut [u8], level: u8) -> Option<()> {
        if !self.enabled(body, 33) {
            return None;
        }
        let burn = self.value(body, 32);
        let pain = self.value(body, 23) + (60. - f32::from(level));
        body[self.offset(33)?] = 0;
        put(body, self.offset(34)?, burn);
        put(body, self.offset(23)?, pain);
        Some(())
    }
    fn dressing_frame(&self, body: &[u8], online: i16, part: u8, care: Care) -> Option<Vec<u8>> {
        let flags: u64 = match care {
            Care::Wash => 0x380400000,
            Care::Poultice(tag @ 36..=38) => 1u64 << (tag - 1),
            Care::Apply | Care::Remove => 0xc001966b8e,
            _ => return None,
        };
        self.part_sync(body, online, part, flags)
    }
    fn part_sync(&self, body: &[u8], online: i16, part: u8, flags: u64) -> Option<Vec<u8>> {
        // Packet 298 selects fields in bit order. Conditional
        // save fields have an explicit zero on the wire.
        if flags >> 42 != 0 || usize::from(part) >= PARTS { return None; }
        let mut frame = crate::server::network_frame::PacketKind::BodyPartSync.start_packet();
        frame.extend(online.to_be_bytes());
        frame.push(part);
        frame.extend(flags.to_be_bytes());
        for index in 0..42 {
            if flags & (1 << index) == 0 {
                continue;
            }
            match index + 1 {
                tag @ (12 | 16 | 30) => frame.extend(self.value(body, tag).to_be_bytes()),
                15 => frame.push(0), // Alcoholic dressings are not issued.
                42 => (), // Overall damage uses the separate update record.
                tag => {
                    let field = self.fields.iter().find(|field| field.tag == tag)?;
                    frame.extend_from_slice(body.get(field.range.clone())?);
                }
            }
        }
        Some(frame)
    }
}

pub(in crate::server) struct MedicalProfile {
    pub(in crate::server) body: Vec<u8>,
    layout: Layout,
    vitals: Vitals,
    frames: Vec<Vec<u8>>,
}
impl MedicalProfile {
    fn stage(body: Vec<u8>, previous: &Vitals) -> Option<Self> {
        let (layout, mut vitals) = load(&body).ok()?;
        vitals.keep_precision(previous);
        Some(Self {
            body,
            layout,
            vitals,
            frames: Vec::new(),
        })
    }
    pub(in crate::server) fn install(self, host: &mut Host<'_>, i: usize) {
        let peer = &mut host.live[i];
        let id = peer.active().unwrap();
        let life = host.survival.lives.get_mut(&id.owner).unwrap();
        host.world
            .records
            .get_mut(&id.owner)
            .unwrap()
            .profile
            .as_mut()
            .unwrap()
            .body = self.body;
        life.note_awards(&self.layout, false);
        life.layout = self.layout;
        life.vitals = self.vitals;
        for frame in self.frames {
            peer.notify(frame);
        }
    }
}
impl Layout {
    pub(in crate::server::survival) fn matches_dressing(
        &self,
        body: &[u8],
        part: u8,
        name: &str,
    ) -> bool {
        self.parts
            .get(usize::from(part))
            .is_some_and(|p| p.enabled(body, 2) && p.dressing_type(body) == Some(name))
    }
}
impl Host<'_> {
    pub(in crate::server) fn stage_dressing(
        &self,
        i: usize,
        j: usize,
        index: u8,
        care: Care,
        name: &str,
        power: f32,
        level: u8,
        roll: f64,
    ) -> Option<(MedicalProfile, Option<MedicalProfile>, bool)> {
        let doctor = self.live[i].active()?;
        let patient = self.live[j].active()?;
        let actor = self.survival.lives.get(&doctor.owner)?;
        let target = self.survival.lives.get(&patient.owner)?;
        let mut body = self.world.records[&patient.owner]
            .profile
            .as_ref()?
            .body
            .clone();
        let part = target.layout.parts.get(usize::from(index))?;
        let wash = care == Care::Wash;
        let panic =
            actor.layout.progress.has_trait("hemophobic") && (wash || part.value(&body, 18) > 0.);
        let spent = wash || (care == Care::Remove && part.value(&body, 12) <= 0.);
        let xp = match care {
            Care::Disinfect | Care::Pill | Care::Bottle | Care::Fluid(_) => return None,
            Care::Poultice(tag) => {
                let value = 10. + (f32::from(level) + 1.) * (0.5 + 0.5 * roll as f32);
                put(&mut body, part.offset(tag)?, value);
                0
            }
            Care::Wash => {
                part.clean_burn(&mut body, level)?;
                10
            }
            Care::Apply => {
                let life = if name.contains("Dirty") {
                    0.
                } else {
                    power + (f32::from(level) + 1.) * (0.5 + 0.5 * roll as f32)
                };
                let earns = part.enabled(&body, 25) && life > 0.;
                part.set_dressing(&mut body, name, Some(life))?;
                if earns { 5 } else { 0 }
            }
            Care::Remove => {
                part.set_dressing(&mut body, name, None)?;
                0
            }
        };
        let mut patient_change = MedicalProfile::stage(body, &target.vitals)?;
        let mut doctor_change = if i != j && (xp > 0 || panic) {
            let prior = self.world.records[&doctor.owner]
                .profile
                .as_ref()?
                .body
                .clone();
            Some(MedicalProfile::stage(prior, &actor.vitals)?)
        } else {
            None
        };
        let attending = doctor_change.as_mut().unwrap_or(&mut patient_change);
        if xp > 0 {
            let updated = progression::first_aid_xp(&attending.body, xp, &self.rates).ok()?;
            *attending = MedicalProfile::stage(updated, &actor.vitals)?;
            let mut f = crate::server::network_frame::PacketKind::PlayerXp.start_packet();
            f.extend(doctor.online().to_be_bytes());
            f.extend(&attending.body[attending.layout.xp.clone()]);
            attending.frames.push(f);
        }
        if panic {
            attending.vitals.stats[13] = (attending.vitals.stats[13] + 50.).min(100.);
            attending
                .layout
                .project(&mut attending.body, &attending.vitals);
            attending.frames.push(
                attending
                    .layout
                    .stats_frame(&attending.body, doctor.online()),
            );
        }
        let part = &patient_change.layout.parts[usize::from(index)];
        patient_change.frames.push(part.dressing_frame(
            &patient_change.body,
            patient.online(),
            index,
            care,
        )?);
        Some((patient_change, doctor_change, spent))
    }
    pub(in crate::server) fn dressing_roll(&self) -> io::Result<f64> {
        draw()
    }
}
