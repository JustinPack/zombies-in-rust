//! Structural v251 character layout. Only the server-issued, unprojected
//! character body is a source here. No offsets come from an incoming packet.
use super::*;
use std::ops::Range;
mod treatment;
mod observation;
mod disease;
mod records;
mod training;
pub(in crate::server) use training::{Exercise, regularity_gain};
pub(super) use disease::Strike;

pub(super) const PARTS: usize = 17;
fn damage_scale(index: usize) -> f32 {
    // The neck has a distinct multiplier on both local loss and bleeding.
    if index == 9 { 5. / 175. } else { 1. / 175. }
}
// BodyPartType order: hands, forearms, upper arms, both torso sections,
// head, neck, groin, thighs, shins and feet.
const DAMAGE: [f32; PARTS] = [
    0.1, 0.1, 0.2, 0.2, 0.3, 0.3, 0.35, 0.4, 0.6, 0.7, 0.4, 0.3, 0.3, 0.2, 0.2, 0.2, 0.2,
];
const MAIN: usize = 38;

struct Input<'a> {
    data: &'a [u8],
    at: usize,
}
impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let b = self.data.get(self.at..end)?;
        self.at = end;
        Some(b)
    }
    fn flag(&mut self) -> Option<bool> {
        match self.take(1)?[0] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn float(&mut self) -> Option<f32> {
        let f = f32::from_be_bytes(self.take(4)?.try_into().ok()?);
        f.is_finite().then_some(f)
    }
    fn floats(&mut self, n: usize) -> Option<()> {
        for _ in 0..n {
            self.float()?;
        }
        Some(())
    }
    fn count(&mut self, max: usize) -> Option<usize> {
        let n = u32::from_be_bytes(self.take(4)?.try_into().ok()?) as usize;
        (n <= max).then_some(n)
    }
    fn short_count(&mut self) -> Option<usize> {
        usize::try_from(i16::from_be_bytes(self.take(2)?.try_into().ok()?)).ok()
    }
    fn key(&mut self) -> Option<&'a str> {
        let n = u16::from_be_bytes(self.take(2)?.try_into().ok()?) as usize;
        if n > 128 {
            return None;
        }
        std::str::from_utf8(self.take(n)?).ok()
    }
    fn text(&mut self) -> Option<()> {
        self.key().map(|_| ())
    }
    // Save and BodyDamageSync order differ. Keep the exact typed field
    // boundaries for examinations, including absent conditional fields.
    fn part(&mut self) -> Option<Part> {
        let mut part = Part {
            fields: Vec::with_capacity(38),
            health: 0,
            cut_copy: 0,
            wetness: 0,
        };
        for tag in [
            39, 3, 7, 2, 4, 9, 11, 10, 1, 12, 17, 16, 40, 14, 13, 18, 22, 23, 19, 20, 25, 8, 21,
            26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 24, 40, 0, 41, 37, 38, 36,
        ] {
            let start = self.at;
            match tag {
                2 | 3 | 4 | 7 | 8 | 9 | 10 | 11 | 17 | 20 | 25 | 26 | 27 | 29 | 31 | 33 | 39 => {
                    self.flag()?;
                }
                24 | 35 => self.text()?,
                12 if !part.enabled(self.data, 2) => continue,
                16 if !part.enabled(self.data, 17) => continue,
                30 if !part.enabled(self.data, 29) => continue,
                1 => {
                    part.health = start;
                    if !(0.0..=100.0).contains(&self.float()?) {
                        return None;
                    }
                }
                _ => {
                    self.float()?;
                }
            }
            // Wetness has no BodyDamageSync tag. Cut time occurs twice
            // in v251; load() takes the second value.
            if tag == 0 {
                part.wetness = start;
                continue;
            }
            if tag == 40 {
                if part.cut_copy == 0 {
                    part.cut_copy = start;
                    continue;
                }
            }
            part.fields.push(Field {
                tag,
                range: start..self.at,
            });
        }
        Some(part)
    }
}
struct Field {
    tag: u8,
    range: Range<usize>,
}
struct Part {
    fields: Vec<Field>,
    health: usize,
    cut_copy: usize,
    wetness: usize,
}
impl Part {
    fn enabled(&self, body: &[u8], tag: u8) -> bool {
        self.fields
            .iter()
            .any(|f| f.tag == tag && body[f.range.start] == 1)
    }
}
pub(super) struct Layout {
    stats: usize,
    parts: Vec<Part>,
    pub(super) thermal: exposure::Thermal,
    thermal_start: Option<usize>,
    main: usize,
    medication: usize,
    pub(super) xp: Range<usize>,
    pub(super) progress: progression::Progress,
    pub(super) pages: Range<usize>,
    pub(super) recipes: Range<usize>,
    pub(super) titles: Range<usize>,
    pub(super) print_media: Range<usize>,
    pub(super) selected_flags: Box<[u8]>,
    pub(super) magazines: Range<usize>,
    pub(super) fitness: Range<usize>,
    training: training::Training,
    mechanics: records::Mechanics,
    known_lines: records::Lines,
    pub(super) craft_history: usize,
    pub(super) outfit: (usize, u8, usize),
    smoke: usize,
    nutrition: usize,
    pub(super) auto_drink: bool,
    auto_drink_at: usize,
    hours: usize,
}
impl Layout {
    pub(super) fn parse(body: &[u8]) -> Option<Self> {
        let (start, training) = starter::inventory_layout(body)?;
        let mut c = Input {
            data: body,
            at: start,
        };
        c.flag()?;
        c.take(4)?; // container looted and capacity
        c.flag()?;
        c.float()?; // asleep and wake time
        let stats = c.at;
        c.floats(STATS)?;
        let parts = (0..PARTS).map(|_| c.part()).collect::<Option<Vec<_>>>()?;
        let main = c.at;
        c.float()?;
        c.flag()?;
        c.float()?;
        c.take(4)?;
        c.flag()?;
        c.floats(6)?;
        if c.at - main != MAIN {
            return None;
        }
        let mut thermal = exposure::Thermal::default();
        let mut thermal_start = None;
        if c.flag()? {
            let header = c.at;
            c.floats(9)?;
            let mut nodes = 0u32;
            for _ in 0..c.count(PARTS)? {
                let index = c.count(PARTS - 1)?;
                if nodes & (1 << index) != 0 {
                    return None;
                }
                nodes |= 1 << index;
                let mut values = [0.; 9];
                for v in &mut values {
                    *v = c.float()?;
                }
                thermal.node(index, values);
            }
            if nodes == (1u32 << PARTS) - 1 {
                thermal_start = Some(header);
            }
        }
        // Traits and XP tables use counts, not a fixed-sized skip. Do not
        // interpret a modded perk table as the following medication fields.
        let xp_start = c.at;
        let mut tail = &body[xp_start..];
        let progress = progression::Progress::read(&mut tail, training)?;
        c.at = body.len() - tail.len();
        let xp = xp_start..c.at;
        c.take(8)?;
        c.flag()?;
        let medication = c.at;
        c.floats(8)?;
        let pages_start = c.at;
        for _ in 0..c.count(512)? {
            c.text()?;
            c.take(4)?;
        }
        let pages = pages_start..c.at;
        c.float()?;
        let recipes_start = c.at;
        for _ in 0..c.count(4096)? {
            c.text()?;
        }
        let recipes = recipes_start..c.at;
        c.take(4)?;
        let smoke = c.at;
        c.floats(3)?; // smoke, beard and hair timers
        for _ in 0..15 {
            c.flag()?;
        }
        let title_start = c.at;
        for _ in 0..c.count(4096)? {
            c.text()?;
            c.take(4)?;
        }
        let titles = title_start..c.at;
        let media_start = c.at;
        for _ in 0..c.count(4096)? {
            c.text()?;
        }
        let print_media = media_start..c.at;
        c.take(8)?; // last animal pet
        let cheats = c.count(256)?;
        let selected_flags = Box::<[u8]>::from(c.take(cheats)?);
        // IsoPlayer follows IsoGameCharacter. Both the worn table and the
        // read-magazine registry list can grow, so parse forward all the
        // way through the player tail instead of assuming a suffix size.
        let hours = c.at;
        c.take(12)?;
        let (mask, hands) = starter::worn_at(body, c.at)?;
        let outfit = (c.at, mask, hands);
        c.at = hands;
        if c.take(4)? != [255; 4] {
            return None;
        }
        c.take(4)?;
        let nutrition = c.at;
        c.floats(5)?;
        c.flag()?;
        c.text()?;
        c.floats(3)?;
        c.text()?;
        for _ in 0..2 {
            c.flag()?;
        }
        let auto_drink_at = c.at;
        let auto_drink = c.flag()?;
        c.take(1)?; // extra info flags
        if c.flag()? {
            c.floats(2)?;
            c.take(1)?;
            c.flag()?;
        }
        let mechanics = records::Mechanics::read_mechanics(&mut c)?;
        let fitness_start = c.at;
        let mut remaining = &body[fitness_start..];
        let training = training::Training::load_fitness(&mut remaining)?;
        c.at = body.len() - remaining.len();
        let fitness = fitness_start..c.at;
        let magazine_start = c.at;
        let n = c.short_count()?;
        c.take(2 * n)?;
        let magazines = magazine_start..c.at;
        let known_lines = records::media_lines(&mut c)?;
        c.take(1)?; // voice type
        let craft_history = c.at;
        history::admit_history(body.get(craft_history..)?)?;
        Some(Self {
            stats,
            parts,
            thermal,
            thermal_start,
            main,
            medication,
            xp,
            progress,
            pages,
            recipes,
            titles,
            print_media,
            selected_flags,
            magazines,
            fitness,
            training,
            mechanics,
            known_lines,
            craft_history,
            outfit,
            smoke,
            nutrition,
            auto_drink,
            auto_drink_at,
            hours,
        })
    }
    pub(super) fn read(&self, b: &[u8]) -> Option<Vitals> {
        let hours = f64::from_be_bytes(b[self.hours..self.hours + 8].try_into().ok()?);
        let v = Vitals {
            stats: std::array::from_fn(|i| number(b, self.stats + 4 * i)),
            nutrition: std::array::from_fn(|i| number(b, self.nutrition + 4 * i)),
            weight: f64::from(number(b, self.nutrition + 16)),
            trend: Default::default(),
            thermal: self.thermal,
            model: self.thermal_start.and_then(|at| thermal::Model::read(b, at)),
            garments: starter::Garments::from_kit(b),
            thermal_damage: number(b, self.main + 34),
            hours,
            smoke: number(b, self.smoke),
            health: std::array::from_fn(|i| number(b, self.parts[i].health)),
            fed: number(b, self.main + 14),
            cold: exposure::Cold {
                risk: number(b, self.main),
                active: b[self.main + 4] != 0,
                strength: number(b, self.main + 5),
                sneeze: f64::from(i32::from_be_bytes(b[self.main + 9..self.main + 13].try_into().ok()?)),
                reduction: number(b, self.main + 22),
            },
            pain_reduction: number(b, self.main + 18),
            reduce_infection: number(b, self.pages.end),
            recovery: Default::default(),
            medication: std::array::from_fn(|i| number(b, self.medication + 4 * i)),
            depress_delta: 0.,
            edible_buff_timer: 0.,
            exhausted_ms: 0,
            idle_square: 0.,
            moodle_sample: Default::default(),
        };
        v.valid().then_some(v)
    }
    pub(super) fn project(&self, b: &mut [u8], v: &Vitals) {
        for (start, values) in [
            (self.stats, &v.stats[..]),
            (self.nutrition, &v.nutrition[..]),
            (self.medication, &v.medication[..]),
        ] {
            for (i, n) in values.iter().enumerate() {
                put(b, start + 4 * i, *n);
            }
        }
        for (p, h) in self.parts.iter().zip(v.health) {
            put(b, p.health, h);
        }
        put(b, self.smoke, v.smoke);
        // This fixed field follows the variable-length bookmarks.
        // Changes here precede any bookmark or recipe splice.
        put(b, self.pages.end, v.reduce_infection);
        put(b, self.nutrition + 16, v.weight as f32);
        put(b, self.main, v.cold.risk);
        b[self.main + 4] = u8::from(v.cold.active);
        put(b, self.main + 5, v.cold.strength);
        b[self.main + 9..self.main + 13].copy_from_slice(&(v.cold.sneeze as i32).to_be_bytes());
        put(b, self.main + 14, v.fed);
        put(b, self.main + 18, v.pain_reduction);
        put(b, self.main + 22, v.cold.reduction);
        if let (Some(at), Some(model)) = (self.thermal_start, &v.model) {
            model.project(b, at);
            put(b, self.main + 34, v.thermal_damage);
        }
        b[self.hours..self.hours + 8].copy_from_slice(&v.hours.to_be_bytes());
    }
    pub(super) fn max_weight(&self, b: &[u8], v: &Vitals) -> i32 {
        let loss = v.strength_penalty(self.bleeding_level(b));
        let weight = self.progress.weight_modifier();
        let factor = self.progress.max_weight_delta();
        (((weight * metabolism::BASE_CAPACITY) as i32 - loss).max(0) as f32 * factor) as i32
    }
    // Read just the committed square's retained sprites. No
    // prediction coordinates or cached client tile names apply.
    fn terrain_pace(world: &WorldHost<'_>, owner: OwnerId, wet: f32, mut base: f32) -> (f32, f32) {
        let Some(picker) = world.pack.picker.as_ref() else { return (base, 1.); };
        let Some(profile) = world.records.get(&owner).and_then(|r| r.profile.as_ref()) else {
            return (base, 1.);
        };
        let tile = profile.position.tile();
        let mut floor = None;
        let mut tree_size = None;
        let mut hedge = false;
        let read = world.map.visit_surface_sprites(tile, |id| {
            let Some((name, fields)) = picker.script_tile(id) else { return; };
            for (key, value) in fields {
                if key.eq_ignore_ascii_case("solidfloor") && floor.is_none() {
                    let natural = name.starts_with("blends_natural_01") || name.starts_with("floors_exterior_natural");
                    let sand = (name.contains("blends_natural_01") || name.contains("floors_exterior_natural_01"))
                        && (matches!(name, "blends_natural_01_0" | "blends_natural_01_5" | "blends_natural_01_6" | "blends_natural_01_7")
                            || name.contains("floors_exterior_natural_24"));
                    floor = Some((natural, sand));
                } else if key == "tree" && tree_size.is_none() {
                    tree_size = Some(value.parse::<u8>().unwrap_or(4).clamp(1, 8));
                } else if key == "Movement" {
                    hedge |= value.eq_ignore_ascii_case("hedgelow") || value.eq_ignore_ascii_case("hedgehigh");
                }
            }
        });
        if read.is_none() { return (base, 1.); }
        if let Some((natural, sand)) = floor && world.power.indoors(tile) == Some(false) {
            if natural { base -= wet * 0.25; }
            if sand { base -= 0.05; }
        }
        // The admitted starter descriptor is unemployed. Small
        // trees count only on low/high hedge movement squares.
        let tree = match tree_size {
            Some(1 | 2) if hedge => 0.8,
            Some(3 | 4) => 0.5,
            _ => 1.,
        };
        (base, tree)
    }
    // The owner receives animation rates alongside the committed
    // damage image. Never feed received animation variables back
    // into collision, elapsed movement or the exertion schedule.
    pub(super) fn injuries_frame(
        &self, world: &WorldHost<'_>, owner: OwnerId, online: i16, b: &[u8], v: &Vitals, wet: f32,
    ) -> Option<Vec<u8>> {
        let load = inventory::carried_load(world, owner, b, self.max_weight(b, v))?;
        let organizing = if self.progress.has_trait("organized") {
            1
        } else if self.progress.has_trait("disorganized") {
            -1
        } else {
            0
        };
        let bags = world.storage.bag_pace(&world.pack.items, &world.controls, owner, organizing);
        let shoe = if self.outfit.1 & 4 != 0 { 1. } else { 0.85 };
        let full = shoe + bags;
        let endurance = 4 - moodles::above(v.stats[3], [0.1, 0.25, 0.5, 0.75]);
        let panic = moodles::above(v.stats[13], [6., 30., 65., 80.]);
        let idle = 0.01 + f32::from(endurance) * 2.5 / 10.;
        let mut base = 0.8 - f32::from(endurance) * 0.15 - f32::from(moodles::load_level(load)) * 0.15;
        if panic >= 3 && self.progress.has_trait("adrenalinejunkie") {
            base += f32::from(panic + 1) / 20.;
        }
        for part in &self.parts[6..=9] {
            if part.injury(b) { base -= 0.1; }
            if part.enabled(b, 2) { base += 0.05; }
        }
        let leg = &self.parts[11];
        let pain = leg.value(b, 23) + leg.value(b, 41) / 3.5;
        if pain > 20. { base -= (pain - 20.) / 100.; }
        let (surface, tree) = Self::terrain_pace(world, owner, wet, base);
        let base = surface * (1. - (1. - full).abs() / 2.);
        let injury = self.foot_injury(b);
        let mut run = (base - 0.15) * full;
        run += f32::from(self.progress.level("Sprinting")) / 20.;
        run -= (injury / 1.5).abs();
        let walk = if injury.abs() > 0.1 { base } else { base * shoe };
        let temperature = if v.model.is_some() {
            let cold = exposure::hypothermia(v.stats[18], v.stats[9]);
            thermal::thermal_movement(cold.max(moodles::heat_level(v.stats[18])))
        } else {
            1.
        };
        // No authoritative strafe variable in the on-foot server
        // model. Use the packet's own default for that field.
        let fields = [idle, 1., injury, walk.min(1.) * temperature * tree, run.min(1.) * temperature * tree];
        if !fields.iter().all(|field| field.is_finite()) {
            return None;
        }
        let mut frame = crate::server::network_frame::PacketKind::PlayerInjuries.start_packet();
        frame.extend(online.to_be_bytes());
        for value in fields { frame.extend(value.to_be_bytes()); }
        Some(frame)
    }
    pub(super) fn damage_frame(&self, b: &[u8], online: i16, maximum: i32, exposure: f32) -> Vec<u8> {
        let mut out = crate::server::network_frame::PacketKind::PlayerDamage.start_packet();
        out.extend(online.to_be_bytes());
        out.extend(maximum.to_be_bytes());
        out.extend(exposure.to_be_bytes());
        out.extend(self.damage_fields(b));
        out
    }
    pub(super) fn damage_fields<'a>(&self, body: &'a [u8]) -> &'a [u8] {
        &body[self.stats + STATS * 4..self.xp.start]
    }
    // Per-part setters never change the wetness stat. A whole-body
    // adjustment changes that stat and each existing reading by the
    // same amount, keeping their different saturation points.
    pub(super) fn adjust_wetness(&self, body: &mut [u8], next: &mut Vitals, delta: f32) -> Option<()> {
        if !delta.is_finite() {
            return None;
        }
        for part in &self.parts {
            let wet = (number(body, part.wetness) + delta).clamp(0., 100.);
            put(body, part.wetness, wet);
        }
        next.stats[21] = (next.stats[21] + delta).clamp(0., 100.);
        Some(())
    }
    pub(super) fn set_part_condition(
        &self, body: &mut [u8], slot: u8, tag: u8, value: f32,
    ) -> Option<()> {
        let part = self.parts.get(usize::from(slot))?;
        let at = match tag {
            0 => part.wetness,
            41 => part.offset(41)?,
            _ => return None,
        };
        if !(0.0..=100.0).contains(&value) {
            return None;
        }
        put(body, at, value);
        Some(())
    }
    pub(super) fn merge_wetness(&self, body: &mut [u8], next: &mut Vitals) -> bool {
        let current = next.stats[21];
        if self.parts.iter().all(|p| number(body, p.wetness) == current) {
            return false;
        }
        let average = self.parts.iter()
            .map(|p| number(body, p.wetness).clamp(0.,100.))
            .sum::<f32>() / PARTS as f32;
        let target = (average + (current - average) * 0.1).clamp(0.,100.);
        next.stats[21] = target;
        self.project_moisture(body, next);
        true
    }
    pub(super) fn project_moisture(&self, body: &mut [u8], next: &Vitals) {
        for part in &self.parts {
            put(body, part.wetness, next.stats[21]);
        }
    }
    // TimedActionScript.applyMuscleStrain is evaluated for each awake
    // action segment. Perk levels above two can reduce existing stiffness.
    pub(super) fn mixing_strain(&self, body: &mut [u8], multiplier: f32, action: &str) -> bool {
        let (skill, scale, parts): (&str, f32, &[usize]) = match action {
            "MixingBowl" => ("Strength", 0.0025, &[1, 3, 5]),
            "Knitting" => ("Tailoring", 0.01, &[9]),
            "SewingCloth" => ("Tailoring", 0.005, &[9]),
            _ => return false,
        };
        let factor = 1. - f32::from(self.progress.level(skill)) * 0.5;
        let strain = multiplier * scale * factor;
        let mut changed = false;
        for &index in parts {
            let part = &self.parts[index];
            let old = part.value(body, 41);
            let next = (old + strain).clamp(0., 100.);
            if old != next {
                put(body, part.offset(41).unwrap(), next);
                changed = true;
            }
        }
        changed
    }
    // Scratch and bleeding timers have unconditional slots in v251. Never
    // flip a conditional flag (e.g. bandaged) without resizing the save.
    pub(super) fn wounds(
        &self,
        body: &mut [u8],
        next: &mut Vitals,
        elapsed: u64,
    ) -> bool {
        let dt = elapsed as f32 * 0.048;
        let mut changed = false;
        for (index, part) in self.parts.iter().enumerate() {
            let scale = damage_scale(index);
            changed |= part.ongoing(body, &mut next.health[index], dt, scale);
            if !self.training.ongoing() && dt > 0. && part.value(body, 41) > 0. {
                let value = (part.value(body, 41) - 0.002 * dt).max(0.);
                put(body, part.offset(41).unwrap(), value);
                changed = true;
            }
            let dressed = part.enabled(body, 2);
            let at = |tag| {
                part.fields
                    .iter()
                    .find(|f| f.tag == tag)
                    .unwrap()
                    .range
                    .start
            };
            let mut scratch = number(body, at(13));
            let mut bleed = number(body, at(18));
            let burn = number(body, at(32));
            if scratch <= 0. && bleed <= 0. && burn <= 0. {
                continue;
            }
            changed = true;
            let scratch_rate = if dressed { 0.00015 } else { 0.00001 };
            let bleed_rate = if dressed { 0.0002 } else { 0.00002 };
            let burn_rate = if dressed { 0.0001 } else { 0.000005 };
            let period = dt.min(scratch.max(0.) / scratch_rate);
            let bleeding = dt.min(bleed.max(0.) / bleed_rate);
            let burning = dt.min(burn.max(0.) / burn_rate);
            if dressed {
                let cost = if number(body, at(19)) > 0. {
                    0.005
                } else {
                    0.0003
                };
                let life =
                    number(body, at(12)) - period * 0.00008 - bleeding * cost - burning * 0.0001;
                put(body, at(12), life.max(0.));
                if life <= 0. {
                    body[at(25)] = 1;
                }
            } else {
                next.health[index] =
                    (next.health[index] - (period * 0.9375 + burning * 3.75) * scale).max(0.);
                next.reduce(0.2857143 * scale * bleeding * (bleed - 0.00001 * bleeding) / 10.);
            }
            if burn > 0. {
                let remaining = (burn - dt * burn_rate).max(0.);
                put(body, at(32), remaining);
                if number(body, at(34)) - remaining >= 20. {
                    put(body, at(34), 0.);
                    body[at(33)] = 1;
                }
            }
            let previous = scratch;
            scratch = (scratch - scratch_rate * dt).max(0.);
            if dressed && previous > 0. {
                let plantain = number(body, at(36));
                let active = period.min(plantain.max(0.) / 0.0008);
                if active > 0. {
                    scratch = (scratch - 0.0001 * active).max(0.);
                    put(body, at(36), (plantain - active * 0.0008).max(0.));
                }
            }
            if bleed > 0. {
                let floor = if part.enabled(body, 20) { 3. } else { 0. };
                bleed = (bleed - bleed_rate * dt).max(floor);
            }
            if previous > 0. && scratch == 0. {
                body[at(25)] = 1;
                body[at(26)] = 1;
                bleed = 0.;
                for tag in [36, 37, 38] {
                    put(body, at(tag), 0.);
                }
            }
            body[at(7)] = u8::from(!dressed && scratch > 0.);
            body[at(4)] = u8::from(!dressed && bleed > 0.);
            put(body, at(13), scratch);
            put(body, at(18), bleed);
        }
        changed
    }
    // Barefoot glass cut: reduce the two feet parts in the committed body
    // and project the same image. Callers stage persistence before publish.
    pub(super) fn glass_wound(&self, body: &mut [u8], v: &mut Vitals) -> bool {
        let mut changed = false;
        for index in [PARTS - 2, PARTS - 1] {
            let old = v.health[index];
            let next = (old - 4.0).max(0.0);
            if next != old {
                v.health[index] = next;
                changed = true;
            }
        }
        if changed {
            self.project(body, v);
        }
        changed
    }
    pub(super) fn stats_frame(&self, b: &[u8], online: i16) -> Vec<u8> {
        let mut out = crate::server::network_frame::PacketKind::PlayerStats.start_packet();
        out.extend(online.to_be_bytes());
        for (start, n) in [
            (self.stats, 4 * STATS),
            (self.nutrition, 20),
            (self.smoke, 4),
            (self.main, MAIN),
        ] {
            out.extend(&b[start..start + n]);
        }
        out
    }
    pub(super) fn infected(&self, body: &[u8]) -> bool {
        self.parts.iter().any(|p| p.enabled(body, 10))
    }
    pub(super) fn wound_stress(&self, body: &[u8]) -> f32 {
        let any = |tag| self.parts.iter().any(|p| p.enabled(body, tag));
        f32::from(u8::from(any(3)) + u8::from(any(7)) + u8::from(any(10) || any(11)))
            * 0.00005
    }
    pub(super) fn wound_level(&self, body: &[u8], factor: f32) -> f32 {
        if factor <= 0. {
            return 0.;
        }
        let sum: f32 = self.parts.iter()
            .filter(|p| p.enabled(body, 17))
            .map(|p| p.value(body, 16))
            .sum();
        (sum * 10. * factor).min(100.)
    }
    pub(super) fn bleeding_parts(&self, body: &[u8]) -> u8 {
        self.parts.iter().filter(|part| part.enabled(body, 4)).count() as u8
    }
    pub(super) fn bleeding_level(&self, body: &[u8]) -> u8 {
        if self.parts[9].enabled(body, 4) { 4 } else { self.bleeding_parts(body).min(4) }
    }
    pub(super) fn fake_infected(&self, body: &[u8]) -> bool {
        self.parts.iter().any(|part| part.enabled(body, 11))
    }
    pub(super) fn asleep(&self, body: &[u8]) -> bool {
        body[self.stats - 5] == 1
    }
    pub(super) fn set_asleep(&self, body: &mut [u8], asleep: bool) {
        body[self.stats - 5] = u8::from(asleep);
        // No alarm time is transmitted with a movement prediction.
        self.set_wake_time(body, -1.);
    }
    pub(super) fn set_wake_time(&self, body: &mut [u8], hour: f32) {
        put(body, self.stats - 4, hour);
    }
    pub(super) fn set_auto_drink(&self, body: &mut [u8], enabled: bool) {
        body[self.auto_drink_at] = u8::from(enabled);
    }
    // The meal sender selects six CharacterStat fields in ORDERED_STATS
    // order, then PF_BodyDamage. The food packet carries nutrition itself.
    pub(super) fn meal_frames(&self, b: &[u8], online: i16) -> [Vec<u8>; 2] {
        let mask = metabolism::MEAL_STATS;
        let mut stats = crate::server::network_frame::PacketKind::SyncPlayerStats.start_packet();
        stats.extend(online.to_be_bytes());
        stats.extend(mask.to_be_bytes());
        for i in 0..STATS {
            if mask & (1 << i) != 0 {
                let at = self.stats + 4 * i;
                stats.extend(&b[at..at + 4]);
            }
        }
        let mut main = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
        main.extend(online.to_be_bytes());
        main.push(8);
        main.extend(&b[self.main..self.main + MAIN]);
        [stats, main]
    }
    pub(super) fn examination(&self, b: &[u8], v: &Vitals, sent: &mut ExamState) -> Vec<Vec<u8>> {
        let mut fields = Vec::with_capacity(PARTS + 1);
        let health = v.overall();
        let pain = [10., 20., 50., 75.].into_iter()
            .filter(|&n| v.stats[PAIN] > n).count() as u8;
        let fake = self.parts.iter().any(|p| p.enabled(b, 11));
        let infection = v.stats[INFECTION];
        let first = sent.is_empty();
        if sent.summary.is_none_or(|(h, p, f, i)| {
            compare_floats(health, h.trunc()) || p != pain || f != fake || compare_floats(infection, i)
        }) {
            let mut general = vec![50];
            general.extend(health.to_be_bytes());
            general.push(pain);
            general.push(u8::from(fake));
            general.extend(infection.to_be_bytes());
            fields.push(general);
            sent.summary = Some((health, pain, fake, infection));
        }
        if first {
            sent.parts.resize_with(self.parts.len(), || ExamPart {
                bits: [0; 42], labels: [Vec::new(), Vec::new()],
            });
        }
        for (i, part) in self.parts.iter().enumerate() {
            // BodyPart.sync has its own order, independent of save
            // order. Supply zeros when a conditional field vanishes.
            let mut values: [Option<&[u8]>; 42] = [None; 42];
            for tag in [12, 16, 30] { values[tag] = Some(&[0; 4]); }
            for f in &part.fields {
                values[usize::from(f.tag)] = Some(&b[f.range.clone()]);
            }
            let mut frame = Vec::new();
            for tag in [
                1, 2, 3, 4, 5, 7, 39, 8, 9, 10, 11, 12, 13, 14, 15, 16, 41, 17, 18, 19,
                40, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38,
            ] {
                if let Some(value) = values[tag]
                    && sent.parts[i].update_field(tag, value, first)
                {
                    if frame.is_empty() { frame.extend([64, i as u8]); }
                    frame.push(tag as u8);
                    frame.extend_from_slice(value);
                }
            }
            if !frame.is_empty() {
                frame.push(65);
                fields.push(frame);
            }
        }
        fields
    }
}
// A full snapshot starts each consent ticket. Future deltas use
// the last value sent, never a value supplied by the observer.
#[derive(Default)]
pub(super) struct ExamState {
    summary: Option<(f32, u8, bool, f32)>,
    parts: Vec<ExamPart>,
}
impl ExamState {
    pub(super) fn is_empty(&self) -> bool { self.summary.is_none() }
}
fn compare_floats(a: f32, b: f32) -> bool {
    a.total_cmp(&0.) != b.total_cmp(&0.) || a as i32 != b as i32
}
struct ExamPart {
    bits: [u32; 42],
    labels: [Vec<u8>; 2],
}
impl ExamPart {
    fn update_field(&mut self, tag: usize, value: &[u8], first: bool) -> bool {
        if matches!(tag, 24 | 35) {
            let label = &mut self.labels[usize::from(tag == 35)];
            if !first && label.as_slice() == value { return false; }
            label.clear();
            label.extend_from_slice(value);
        } else {
            let old = &mut self.bits[tag];
            let bits = match value {
                [flag] => {
                    if !first && *old == u32::from(*flag) { return false; }
                    u32::from(*flag)
                }
                [a, b, c, d] => {
                    let v = f32::from_be_bytes([*a, *b, *c, *d]);
                    if !first && !compare_floats(v, f32::from_bits(*old)) { return false; }
                    v.to_bits()
                }
                _ => return false,
            };
            *old = bits;
        }
        true
    }
}
fn number(b: &[u8], at: usize) -> f32 {
    f32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}
fn put(b: &mut [u8], at: usize, n: f32) {
    b[at..at + 4].copy_from_slice(&n.to_be_bytes());
}
impl Vitals {
    pub(super) fn overall(&self) -> f32 {
        let lost: f32 = self
            .health
            .iter()
            .zip(DAMAGE)
            .map(|(h, weight)| (100. - h) * weight)
            .sum();
        (100. - lost).max(0.)
    }
    pub(super) fn reduce(&mut self, amount: f32) {
        if amount <= 0. {
            return;
        }
        for (h, weight) in self.health.iter_mut().zip(DAMAGE) {
            *h = (*h - amount / PARTS as f32 / weight).max(0.);
        }
    }
    pub(super) fn health_frame(&self, online: i16) -> Vec<u8> {
        let mut out = crate::server::network_frame::PacketKind::PlayerHealth.start_packet();
        out.extend(online.to_be_bytes());
        for h in self.health {
            out.extend(h.to_be_bytes());
        }
        out
    }
}
