//! v251 CharacterTraits + XP.save. The body remains the single source of
//! truth: variable-sized XP tables are never patched at guessed offsets.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
pub(super) mod traits;
pub(super) mod inactivity;
mod snapshot;
pub(in crate::server) mod global;
mod ordered;
use ordered::Skills;

pub(in crate::server) const SKILLS: &[&str] = &[
    "Fitness",
    "Strength",
    "Lightfoot",
    "Nimble",
    "Sprinting",
    "Sneak",
    "Woodwork",
    "Carving",
    "Cooking",
    "Electricity",
    "Doctor",
    "Glassmaking",
    "FlintKnapping",
    "Masonry",
    "Blacksmith",
    "Mechanics",
    "Pottery",
    "Tailoring",
    "MetalWelding",
    "Fishing",
    "PlantScavenging",
    "Tracking",
    "Trapping",
    "Farming",
    "Husbandry",
    "Butchering",
    "Maintenance",
    "Axe",
    "Blunt",
    "SmallBlunt",
    "LongBlade",
    "SmallBlade",
    "Spear",
    "Aiming",
    "Reloading",
];
// Save records use IDs but perk packets and script indices follow declaration order.
// This includes untrained category and sentinel entries outside SKILLS.
pub(in crate::server) const PERK_IDS: &[&str] = &[
    "None", "Agility", "Cooking", "Melee", "Crafting", "Fitness",
    "Strength", "Blunt", "Axe", "Lightfoot", "Nimble", "Sprinting",
    "Sneak", "Woodwork", "Aiming", "Reloading", "Farming", "Survivalist",
    "Fishing", "Trapping", "Passiv", "Firearm", "PlantScavenging", "Doctor",
    "Electricity", "Blacksmith", "MetalWelding", "Melting", "Mechanics", "Spear",
    "Maintenance", "SmallBlade", "LongBlade", "SmallBlunt", "Combat", "Tailoring",
    "Tracking", "Husbandry", "FlintKnapping", "Masonry", "Pottery", "Carving",
    "Butchering", "Glassmaking", "FarmingCategory", "PhysicalCategory", "MAX",
];

pub(in crate::server) fn perk_costs(skill: &str) -> [i32; 10] {
    let costs = match skill {
        "Strength" | "Fitness" => [
            1000, 2000, 4000, 6000, 12000, 20000, 40000, 60000, 80000, 100000,
        ],
        _ => [50, 100, 200, 500, 1000, 2000, 3000, 4000, 5000, 6000],
    };
    costs.map(|points| points * 3 / 2)
}

fn threshold(skill: &str, level: u8) -> f32 {
    perk_costs(skill)[..level as usize].iter().sum::<i32>() as f32
}

pub(in crate::server) fn perk_unit(skill: &str, level: u8, points: f32) -> Option<f32> {
    if !PERK_IDS.contains(&skill) || level > 10 || !points.is_finite() {
        return None;
    }
    if level == 10 {
        return Some(1.);
    }
    let earned = points - threshold(skill, level);
    let cost = perk_costs(skill)[usize::from(level)] as f32;
    Some((f32::from(level) * 0.1 + (earned / cost) * 0.1).clamp(0., 1.))
}

// Only runs on a fresh server template. Use absolute perk levels here:
// ordinary awards apply multipliers, caps and dietary adjustments that do
// not apply to the initial grant. Global XP still follows the load rule.
pub(in crate::server) fn starting_build(
    body: &mut Vec<u8>,
    passives: [&str; 2],
    level: u8,
    voice: u8,
) -> Option<()> {
    let (layout, mut vitals) = load(body).ok()?;
    let mut progress = layout.progress.clone();
    let globals = progress.header.strip_prefix(&[0, 0, 0, 0])?;
    if globals.len() != 12 || !progress.boosts.is_empty() {
        return None;
    }
    for skill in passives {
        if !SKILLS.contains(&skill)
            || level > 10
            || progress.training.perk(skill) != level.min(3)
            || !progress.points.can_store(skill)
            || !progress.levels.can_store(skill)
        {
            return None;
        }
        progress.levels.insert(skill.to_owned(), level);
        progress
            .points
            .insert(skill.to_owned(), threshold(skill, level));
    }
    vitals.stats[5] = f32::from(progress.level("Fitness")) / 5. - 1.;
    layout.project(body, &vitals);
    // IsoPlayer.load reads the replicated voice byte after the descriptor.
    // Write it before the XP splice changes the character tail offsets.
    *body.get_mut(layout.craft_history.checked_sub(1)?)? = voice;
    body.splice(layout.xp, progress.encode());
    let (issued, _) = load(body).ok()?;
    (issued.progress.traits.is_empty()
        && passives
            .iter()
            .all(|key| issued.progress.level(key) == level))
    .then_some(())
}
#[derive(Default)]
pub(in crate::server) struct Rates {
    values: HashMap<String, f32>,
    individual: bool,
    pub(super) minutes_per_page: Option<f64>,
    pub(super) wound_factor: Option<f32>,
    pub(super) discomfort_factor: Option<f32>,
}
impl Rates {
    pub(in crate::server) fn parse(mut input: &[u8]) -> Option<Self> {
        input = input.strip_prefix(b"SAND")?;
        if stock::int(&mut input)? != 251 || stock::int(&mut input)? != 6 {
            return None;
        }
        let count = stock::int(&mut input)?;
        if count > 4096 {
            return None;
        }
        let mut out = Self::default();
        let mut toggle = None;
        for _ in 0..count {
            let name = stock::text(&mut input, 1024)?;
            let value = stock::text(&mut input, 32767)?;
            if name == b"WoundInfectionFactor" || name == b"DiscomfortFactor" {
                let slot = if name == b"WoundInfectionFactor" {
                    &mut out.wound_factor
                } else {
                    &mut out.discomfort_factor
                };
                let factor = std::str::from_utf8(value).ok()?.parse::<f64>().ok()?;
                if !(0.0..=10.0).contains(&factor) || slot.replace(factor as f32).is_some() {
                    return None;
                }
                continue;
            }
            if name == b"MinutesPerPage" {
                let minutes = std::str::from_utf8(value).ok()?.parse::<f64>().ok()?;
                if !(0.0..=60.0).contains(&minutes)
                    || out.minutes_per_page.replace(minutes).is_some()
                {
                    return None;
                }
                continue;
            }
            let Some(name) = name.strip_prefix(b"MultiplierConfig.") else {
                continue;
            };
            let name = std::str::from_utf8(name).ok()?;
            let value = std::str::from_utf8(value).ok()?;
            if name == "GlobalToggle" {
                if toggle.replace(value.parse::<bool>().ok()?).is_some() {
                    return None;
                }
            } else if name == "Global" || SKILLS.contains(&name) {
                let n = value.parse::<f32>().ok()?;
                if !(0.0..=1000.).contains(&n) || out.values.insert(name.to_owned(), n).is_some() {
                    return None;
                }
            }
        }
        out.individual = toggle == Some(false);
        Some(out)
    }
    fn rate(&self, skill: &str) -> f32 {
        *self
            .values
            .get(if self.individual { skill } else { "Global" })
            .unwrap_or(&1.)
    }
}
#[derive(Clone)]
pub(super) struct Progress {
    header: Vec<u8>,
    training: starter::Boosts,
    traits: BTreeSet<String>,
    points: Skills<f32>,
    levels: Skills<u8>,
    boosts: Skills<(f32, u8, u8)>,
}
fn string(input: &mut &[u8]) -> Option<String> {
    let key = std::str::from_utf8(stock::text(input, 128)?).ok()?;
    (!key.is_empty()).then(|| key.to_owned())
}
fn float(input: &mut &[u8]) -> Option<f32> {
    let n = f32::from_bits(stock::int(input)?);
    n.is_finite().then_some(n)
}
fn entries<T>(
    b: &mut &[u8],
    mut value: impl FnMut(&mut &[u8]) -> Option<T>,
) -> Option<Skills<T>> {
    let n = stock::int(b)?;
    if n as usize > ordered::MAX_SKILLS {
        return None;
    }
    let mut map = Skills::empty();
    for _ in 0..n {
        let key = string(b)?;
        if map.insert(key, value(b)?).is_some() {
            return None;
        }
    }
    Some(map)
}
impl Progress {
    pub(super) fn read(b: &mut &[u8], training: starter::Boosts) -> Option<Self> {
        let original = *b;
        let count = stock::int(b)?;
        if count > 256 {
            return None;
        }
        // CharacterTraits.save writes ResourceLocation names. Preserve the
        // complete table verbatim in the XP header, including unknown traits.
        // Only the stock namespace can confer a built-in effect.
        let mut traits = BTreeSet::new();
        for _ in 0..count {
            let name = string(b)?.to_ascii_lowercase();
            let (namespace, path) = name.split_once(':').unwrap_or(("base", &name));
            if namespace == "base" {
                traits.insert(path.to_owned());
            }
        }
        float(b)?;
        stock::int(b)?;
        stock::int(b)?;
        let header = original[..original.len() - b.len()].to_vec();
        let points = entries(b, float)?;
        let levels = entries(b, |b| {
            u8::try_from(stock::int(b)?).ok().filter(|&v| v <= 10)
        })?;
        let boosts = entries(b, |b| {
            let value = float(b)?;
            let [lo, hi, tail @ ..] = *b else {
                return None;
            };
            if lo > hi || *hi > 10 || value < 0. {
                return None;
            }
            *b = tail;
            Some((value, *lo, *hi))
        })?;
        Some(Self {
            header,
            training,
            traits,
            points,
            levels,
            boosts,
        })
    }
    pub(super) fn has_trait(&self, path: &str) -> bool {
        self.traits.contains(path)
    }
    fn learning_rate(&self, skill: &str) -> f32 {
        experience_scale(
            skill, self.training.perk(skill), self.has_trait("fastlearner"),
            self.has_trait("slowlearner"), self.has_trait("pacifist"), self.has_trait("crafty"),
        )
    }
}

pub(in crate::server) fn experience_scale(
    skill: &str, training: u8, fast: bool, slow: bool, pacifist: bool, crafty: bool,
) -> f32 {
        let passive = matches!(skill, "Fitness" | "Strength");
        let exempt = passive || skill == "Sprinting";
        let mut rate = match training {
            0 if !exempt => 0.25,
            1 if skill == "Sprinting" => 1.25,
            2 if !passive => 1.33,
            3.. if !passive => 1.66,
            _ => 1.,
        };
        if !passive && fast {
            rate *= 1.3;
        }
        if !exempt && slow {
            rate *= 0.7;
        }
        if pacifist
            && matches!(
                skill,
                "SmallBlade" | "LongBlade" | "SmallBlunt" | "Spear" | "Blunt" | "Axe" | "Aiming"
            )
        {
            rate *= 0.75;
        }
        if crafty
            && matches!(
                skill,
                "Woodwork"
                    | "Carving"
                    | "Cooking"
                    | "Electricity"
                    | "Glassmaking"
                    | "FlintKnapping"
                    | "Masonry"
                    | "Blacksmith"
                    | "Mechanics"
                    | "Pottery"
                    | "Tailoring"
                    | "MetalWelding"
            )
        {
            rate *= 1.3;
        }
        rate
}

impl Progress {
    pub(super) fn level(&self, key: &str) -> u8 {
        self.levels.get(key).copied().unwrap_or_default()
    }
    fn points(&self, key: &str) -> f32 {
        self.points.get(key).copied().unwrap_or_default()
    }
    pub(super) fn encode(&self) -> Vec<u8> {
        let mut out = self.header.clone();
        self.project_global(&mut out);
        out.extend((self.points.len() as u32).to_be_bytes());
        for (k, v) in self.points.saved_order() {
            stock::utf(&mut out, k.as_bytes());
            out.extend(v.to_be_bytes());
        }
        out.extend((self.levels.len() as u32).to_be_bytes());
        for (k, v) in self.levels.saved_order() {
            stock::utf(&mut out, k.as_bytes());
            out.extend(u32::from(*v).to_be_bytes());
        }
        out.extend((self.boosts.len() as u32).to_be_bytes());
        for (k, (v, lo, hi)) in self.boosts.saved_order() {
            stock::utf(&mut out, k.as_bytes());
            out.extend(v.to_be_bytes());
            out.extend([*lo, *hi]);
        }
        out
    }
    pub(super) fn study(&mut self, skill: &str, value: f32, low: u8, high: u8) -> Option<bool> {
        if value <= self.boosts.get(skill).map_or(0., |old| old.0) {
            return Some(false);
        }
        if !self.boosts.can_store(skill) {
            return None;
        }
        self.boosts.insert(skill.to_owned(), (value, low, high));
        Some(true)
    }
    fn apply(&mut self, award: &Award, v: &mut Vitals, rates: &Rates, use_book: bool) -> io::Result<()> {
        let skill = award.skill.as_str();
        let mut change = award.amount;
        if !award.valid() {
            return Err(invalid());
        }
        let level = self.level(skill);
        let protein = v.nutrition[1];
        if skill == "Fitness" && !self.fitness_allowed(level) {
            return Ok(());
        }
        if skill == "Strength" {
            if protein > 50. && protein < 300. {
                change *= 1.5;
            } else if protein < -300. {
                change *= 0.7;
            }
        }
        // AddXPNoMultiplier temporarily excludes the book, including
        // expiry on crossing a threshold. Training and diet still apply.
        let boost = self.boosts.get(skill).copied().filter(|_| use_book);
        if !award.raw {
            change *= self.learning_rate(skill);
            if let Some((factor, _, _)) = boost {
                change *= factor.max(1.);
            }
            change *= rates.rate(skill);
        }
        if !change.is_finite() {
            return Err(invalid());
        }
        let old = self.points(skill);
        let new = (old + change).clamp(0., threshold(skill, 10));
        if new == old || !self.points.can_store(skill) {
            return Ok(());
        }
        let mut next = level;
        while next < 10 && old < threshold(skill, next + 1) && new >= threshold(skill, next + 1) {
            next += 1;
        }
        while next > 0 && old >= threshold(skill, next) && new < threshold(skill, next) {
            next -= 1;
        }
        if next != level {
            if !self.levels.can_store(skill) || !self.passive_level(skill, next)? {
                // The level change and any corresponding trait must fit
                // together. Do not partially consume a study multiplier.
                return Ok(());
            }
            self.levels.insert(skill.to_owned(), next);
        }
        if let Some((_, lo, hi)) = boost {
            let min = threshold(skill, lo.saturating_sub(1));
            let max = threshold(skill, hi);
            if old >= min && new < min || old < max && new >= max {
                self.boosts.remove(skill);
            }
        }
        self.points.insert(skill.to_owned(), new);
        if skill == "Fitness" {
            v.stats[5] = f32::from(next) / 5. - 1.;
        }
        Ok(())
    }
}
pub(in crate::server) struct Award {
    pub skill: String,
    pub amount: f32,
    pub raw: bool,
}
// Queued only by successful profile commits. A failed listener
// cannot replay the consumed delta on a later server update.
pub(in crate::server) struct Notice {
    pub skill: &'static str,
    pub before: u8,
    pub after: u8,
    pub amount: f32,
    pub loaded: bool,
    pub order: usize,
}
#[derive(Default)]
pub(super) struct Notices {
    entries: Vec<Notice>,
    overflow: bool,
}
impl Notices {
    fn push(&mut self, notice: Notice) {
        if self.entries.len() < 256 {
            self.entries.push(notice);
        } else {
            self.overflow = true;
        }
    }
}
fn perk_halo(
    online: i16, skill: &str,
    translations: Option<&crate::server::lua::TranslationCatalog>,
) -> Vec<u8> {
    let tag = match skill {
        "Woodwork" => "Carpentry",
        "PlantScavenging" => "Foraging",
        "Lightfoot" => "Lightfooted",
        "Sneak" => "Sneaking",
        other => other,
    };
    let key = format!("IGUI_perks_{tag}");
    let label = translations.and_then(|c| c.perk_label(&key)).unwrap_or(&key);
    let line = format!("[col=0,255,0]+1 {label}[/] [img=media/ui/ArrowUp.png,0,255,0]");
    let mut f = crate::server::network_frame::PacketKind::HaloText.start_packet();
    f.extend(online.to_be_bytes());
    stock::utf(&mut f, line.as_bytes());
    stock::utf(&mut f, b"[br/]");
    f
}
impl Life {
    // Queue only after an XP image commits. As in the game's
    // overhead queue, repeated lines coalesce until publication.
    fn earned_level(&mut self, skill: &'static str) {
        if self.vitals.hours > 1. / 60. && !self.perk_halos.contains(&skill) {
            self.perk_halos.push(skill);
        }
    }
    pub(super) fn note_awards(&mut self, layout: &Layout, loaded: bool) {
        if loaded && self.notices.is_none() { return; }
        let new = &layout.progress;
        for &skill in SKILLS {
            let before = self.layout.progress.level(skill);
            let after = new.level(skill);
            if !loaded && after > before { self.earned_level(skill); }
            let Some(out) = &mut self.notices else { continue };
            let amount = new.points(skill) - self.layout.progress.points(skill);
            if before != after || !loaded && amount != 0. {
                out.push(Notice { skill, before, after, amount, loaded, order: 0 });
            }
        }
    }
}
impl Simulation {
    pub(in crate::server) fn has_notices(&self) -> bool {
        self.lives.values().any(|life| {
            life.notices.as_ref().is_some_and(|q| !q.entries.is_empty() || q.overflow)
        })
    }
    pub(in crate::server) fn take_notices(&mut self, peers: &[Peer]) -> io::Result<Vec<(i16, Notice)>> {
        let mut result = Vec::new();
        for peer in peers {
            let Some(id) = peer.active() else { continue };
            let Some(life) = self.lives.get_mut(&id.owner) else { continue };
            if life.link != peer.link { continue }
            let Some(q) = &mut life.notices else { continue };
            if q.overflow { return Err(invalid()) }
            result.extend(q.entries.drain(..).map(|item| (id.online(), item)));
        }
        result.sort_by_key(|(_, notice)| notice.order);
        Ok(result)
    }
    pub(in crate::server) fn stop_notices(&mut self) {
        for life in self.lives.values_mut() {
            life.notices = None;
        }
    }
}
pub(in crate::server) enum CharacterChange<A = Award> {
    Experience(A, bool, usize),
    Stat(u8, f32),
    BodyWater(f32),
    PartWater(u8, f32),
    PartStrain(u8, f32),
    Nutrition(u8, f32),
    Weight(f64, f32),
    WeightTraits,
    Trend(u8, bool),
    AutoDrink(bool),
    ForceAwake,
    WakeTime(f32),
    Effect(u8, f32),
    Dose(u8, f32),
    Recovery(u8, f64),
    Bookmark(i32, String, i32),
    Study(i32, String, f32, u8, u8),
    ScriptMultiplier(String,f32,u8,u8),
    MediaLines(bool, Vec<(String, bool)>),
    PrintReads(Vec<(String, i32)>, Vec<String>),
    CraftHistory(Vec<(String, i32, f64)>),
    Training {
        reset: bool,
        removed: Vec<String>,
        practice: Option<Vec<(String, f32)>>,
    },
}
impl Award {
    fn valid(&self) -> bool {
        SKILLS.contains(&self.skill.as_str()) && (-1_000_000.0..=1_000_000.).contains(&self.amount)
    }
}
struct Update {
    body: Vec<u8>,
    layout: Layout,
    vitals: Vitals,
    notices: Vec<Notice>,
    force_awake: bool,
    wake_time: Option<f32>,
}
fn update(prior: &[u8], awards: &[Award], rates: &Rates) -> io::Result<Update> {
    apply_awards(prior, awards, rates, false)
}
fn apply_awards(
    prior: &[u8],
    awards: &[Award],
    rates: &Rates,
    earned_before_rest: bool,
) -> io::Result<Update> {
    apply_changes(
        prior,
        awards.iter().map(|a| CharacterChange::Experience(a, true, 0)),
        rates,
        earned_before_rest,
        None,
    )
}
// Replay one admission's ordered script effects in a private profile.
// A nutrition edit affects later XP awards but never preceding ones.
fn apply_changes<A: std::borrow::Borrow<Award>>(
    prior: &[u8],
    changes: impl IntoIterator<Item = CharacterChange<A>>,
    rates: &Rates,
    earned_before_rest: bool,
    admitted: Option<&Vitals>,
) -> io::Result<Update> {
    let (mut layout, mut vitals) = load(prior)?;
    if let Some(live) = admitted {
        vitals.keep_precision(live);
    }
    if vitals.overall() <= 0. {
        return Err(invalid());
    }
    let (old, descriptor) = starter::Inactivity::prefix(prior).ok_or_else(invalid)?;
    let mut timers = old;
    let can_train = earned_before_rest || !layout.asleep(prior);
    let mut encode_xp = false;
    let mut project = false;
    let mut notices = Vec::new();
    let mut crafts = None;
    let mut training = None;
    let mut line_edits = None;
    let mut paper = None;
    let mut bookmarks = Vec::new();
    let mut auto_drink = None;
    let mut force_awake = false;
    let mut wake_time = None;
    let mut body = prior.to_vec();
    for change in changes {
        match change {
            CharacterChange::Experience(a, use_book, order) => {
                let award = a.borrow();
                if !award.valid() {
                    return Err(invalid());
                }
                if !can_train {
                    continue;
                }
                let before = layout.progress.points(&award.skill);
                let level = layout.progress.level(&award.skill);
                layout.progress.apply(award, &mut vitals, rates, use_book)?;
                let amount = layout.progress.points(&award.skill) - before;
                if admitted.is_some() && amount != 0. {
                    let skill = SKILLS.iter().copied().find(|&key| key == award.skill.as_str()).ok_or_else(invalid)?;
                    notices.push(Notice {
                        skill, before: level, after: layout.progress.level(skill),
                        amount, loaded: false, order,
                    });
                }
                if amount > 0. {
                    timers.credit(&award.skill);
                }
                encode_xp = true;
            }
            CharacterChange::Stat(field, value) => {
                *vitals.stats.get_mut(usize::from(field)).ok_or_else(invalid)? = value;
            }
            CharacterChange::BodyWater(delta) => {
                layout.adjust_wetness(&mut body, &mut vitals, delta).ok_or_else(invalid)?;
            }
            CharacterChange::PartWater(slot, value) => {
                layout.set_part_condition(&mut body, slot, 0, value).ok_or_else(invalid)?;
            }
            CharacterChange::PartStrain(slot, value) => {
                layout.set_part_condition(&mut body, slot, 41, value).ok_or_else(invalid)?;
            }
            CharacterChange::Nutrition(field, value) => {
                *vitals.nutrition.get_mut(usize::from(field)).ok_or_else(invalid)? = value;
            }
            CharacterChange::Weight(kg, multiplier) => {
                if !kg.is_finite() || !multiplier.is_finite() || multiplier < 0. {
                    return Err(invalid());
                }
                vitals.set_weight(kg, multiplier);
                // Death and corpse creation commit together in the survival
                // loop. A script checkpoint cannot commit half this transition.
                if vitals.overall() <= 0. {
                    return Err(invalid());
                }
            }
            CharacterChange::WeightTraits => {
                let selected = weight::category(vitals.weight);
                if !layout.progress.replace_group(weight::TRAITS, selected)? {
                    return Err(invalid());
                }
                encode_xp = true;
            }
            CharacterChange::Trend(index, enabled) => {
                *vitals.trend.0.get_mut(usize::from(index)).ok_or_else(invalid)? = enabled;
                continue;
            }
            CharacterChange::AutoDrink(enabled) => {
                auto_drink = Some(enabled);
                continue;
            }
            CharacterChange::ForceAwake => {
                // A wake request must not advance the sleep clock
                // or authorize XP in the same script event.
                force_awake = admitted.is_some() && layout.asleep(prior);
                continue;
            }
            CharacterChange::WakeTime(hour) => {
                if admitted.is_none() || !layout.asleep(prior)
                    || hour != -1. && !(0.0..=24.0).contains(&hour)
                {
                    return Err(invalid());
                }
                wake_time = Some(if hour == 0. { 9. } else { hour });
                continue;
            }
            CharacterChange::Effect(field, value) => {
                vitals.set_effect(field, value).ok_or_else(invalid)?;
            }
            CharacterChange::Dose(field, amount) => {
                vitals.dose(field, amount).ok_or_else(invalid)?;
            }
            CharacterChange::Recovery(field, rate) => {
                let value = if field == 6 && layout.progress.has_trait("desensitized") {
                    0.
                } else {
                    rate
                };
                vitals.recovery.assign(field, value).ok_or_else(invalid)?;
                continue;
            }
            CharacterChange::CraftHistory(rows) => {
                if crafts.replace(rows).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            CharacterChange::Bookmark(_, name, pages) => {
                bookmarks.push((name, pages));
                continue;
            }
            CharacterChange::ScriptMultiplier(skill,value,low,high)=>{
                // Only the trusted server global queues a direct multiplier.
                // Book progress still uses the item-bound Study change below.
                if !SKILLS.contains(&skill.as_str()) || !value.is_finite() || value<0.
                    || low>high || high>10 || !layout.progress.boosts.can_store(&skill)
                {return Err(invalid())}
                layout.progress.boosts.insert(skill,(value,low,high));
                encode_xp=true;
            }
            CharacterChange::Study(_, skill, value, low, high) => {
                // Recheck the eligible level in event order. A preceding
                // XP award can have exhausted this volume in this batch.
                let level = layout.progress.level(&skill) + 1;
                if !can_train || !(low..=high).contains(&level)
                    || !layout.progress.study(&skill, value, low, high).ok_or_else(invalid)?
                {
                    continue;
                }
                encode_xp = true;
            }
            CharacterChange::MediaLines(clear, changes) => {
                if line_edits.replace((clear, changes)).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            CharacterChange::PrintReads(titles, media) => {
                if paper.replace((titles, media)).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            CharacterChange::Training { reset, removed, practice } => {
                if training.is_some() {
                    return Err(invalid());
                }
                training = Some(layout.edit_training(reset, removed, practice).ok_or_else(invalid)?);
                continue;
            }
        }
        if !vitals.valid() {
            return Err(invalid());
        }
        project = true;
    }
    if !project && crafts.is_none() && training.is_none() && auto_drink.is_none() && wake_time.is_none()
        && line_edits.is_none() && paper.is_none() && bookmarks.is_empty()
    {
        return Ok(Update { body, layout, vitals, notices, force_awake, wake_time });
    }
    if project {
        layout.project(&mut body, &vitals);
    }
    if let Some(enabled) = auto_drink {
        layout.set_auto_drink(&mut body, enabled);
    }
    if let Some(hour) = wake_time {
        layout.set_wake_time(&mut body, hour);
    }
    // Rewrite from the highest original offset down so a single event
    // can change the size of every section without shifting a later edit.
    if let Some(rows) = crafts {
        history::replace_history(&mut body, &layout, rows).ok_or_else(invalid)?;
    }
    if let Some((clear, changes)) = line_edits {
        layout.edit_lines(&mut body, clear, &changes).ok_or_else(invalid)?;
    }
    if let Some(fields) = training {
        body.splice(layout.fitness.clone(), fields);
    }
    if let Some((titles, media)) = paper {
        print_history::script_reads(&mut body, &layout.titles, &layout.print_media, &titles, &media)
            .ok_or_else(invalid)?;
    }
    reading::script_bookmarks(&mut body, &layout, &bookmarks).ok_or_else(invalid)?;
    if encode_xp {
        body.splice(layout.xp, layout.progress.encode());
    }
    if timers != old {
        timers.store(&mut body, descriptor);
    }
    if body.len() > 65536 {
        return Err(invalid());
    }
    let (layout, mut saved) = load(&body)?;
    if admitted.is_some() {
        saved.keep_precision(&vitals);
    }
    Ok(Update {
        body,
        layout,
        vitals: saved,
        notices,
        force_awake,
        wake_time,
    })
}
pub(super) fn first_aid_xp(prior: &[u8], amount: u8, rates: &Rates) -> io::Result<Vec<u8>> {
    let award = Award {
        skill: "Doctor".to_owned(),
        amount: f32::from(amount),
        raw: false,
    };
    Ok(update(prior, &[award], rates)?.body)
}
pub(super) fn exercise_xp(prior: &[u8], amounts: [u8; 2], rates: &Rates) -> io::Result<Vec<u8>> {
    let awards = ["Strength", "Fitness"]
        .into_iter()
        .zip(amounts)
        .filter(|(_, amount)| *amount != 0)
        .map(|(skill, amount)| Award {
            skill: skill.to_owned(),
            amount: f32::from(amount),
            raw: false,
        })
        .collect::<Vec<_>>();
    Ok(update(prior, &awards, rates)?.body)
}
// Separate real-time eligibility windows for XpUpdate.onPlayerMove. A
// successful roll waits for the same checkpoint as the accepted footsteps.
#[derive(Default, Clone, Copy)]
pub(super) struct Practice {
    next: [u64; 5],
    awards: [u8; 5],
}
impl Practice {
    fn chance(&mut self, slot: usize, ms: u64) -> io::Result<()> {
        use ring::rand::{SecureRandom, SystemRandom};
        if ms <= self.next[slot] {
            return Ok(());
        }
        let mut bytes = [0; 4];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| io::Error::other("movement XP random source"))?;
        self.next[slot] = ms.saturating_add(1000);
        if (u64::from(u32::from_be_bytes(bytes)) * 20) >> 32 == 0 {
            self.awards[slot] = self.awards[slot].saturating_add(1);
        }
        Ok(())
    }
    pub(super) fn on_move(
        &mut self,
        ms: u64,
        gait: Gait,
        endurance: f32,
        burden: impl FnOnce() -> Option<f32>,
    ) -> io::Result<()> {
        if matches!(gait, Gait::Run | Gait::Sprint) && endurance > 0.5 {
            self.chance(0, ms)?;
            self.chance(1, ms)?;
        }
        if ms > self.next[2] && burden().is_some_and(|ratio| ratio > 0.5) {
            self.chance(2, ms)?;
        }
        Ok(())
    }
    pub(super) fn hidden_step(&mut self, ms: u64, elapsed: f32, rng: &mut climate::WeatherRandom) {
        // One pair of rolls per fresh accepted step, even when
        // multiple observers failed to spot the same player.
        let bound = (1100. / elapsed.clamp(1., 48.)).floor() as u32;
        for slot in 3..5 {
            if self.next[slot] > ms { continue; }
            self.next[slot] = ms.saturating_add(1000);
            if rng.next_int(bound) == 0 {
                self.awards[slot] = self.awards[slot].saturating_add(1);
            }
        }
    }
    pub(super) fn committed(&mut self) {
        self.awards.fill(0);
    }
    fn append_to(&self, awards: &mut Vec<Award>) {
        let grants = [("Fitness", 1.), ("Sprinting", 1.), ("Strength", 2.), ("Sneak", 1.), ("Lightfoot", 1.)];
        for ((skill, amount), rolls) in grants.into_iter().zip(self.awards) {
            for _ in 0..rolls {
                awards.push(Award {
                    skill: skill.to_owned(),
                    amount,
                    raw: false,
                });
            }
        }
    }
}
impl WorldHost<'_> {
    pub(super) fn exhausted_fitness(
        &self,
        owner: OwnerId,
        body: &mut Vec<u8>,
        next: &mut Vitals,
        rates: &Rates,
        practice: Practice,
    ) -> io::Result<Option<Layout>> {
        use ring::rand::{SecureRandom, SystemRandom};
        // At 10 Hz the dedicated multiplier is 4.8. The stock integer
        // bound truncates 300 / 4.8 to 62. A delayed host has the same
        // bounded catch-up horizon as the survival integrator.
        let ticks = (next.exhausted_ms / 100).min(600) as usize;
        next.exhausted_ms %= 100;
        if ticks == 0 && practice.awards == [0; 5] || next.overall() <= 0. {
            return Ok(None);
        }
        let mut random = vec![0; ticks * 4];
        if ticks > 0 {
            SystemRandom::new()
                .fill(&mut random)
                .map_err(|_| io::Error::other("fitness random source"))?;
        }
        let mut awards = random
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .filter(|bytes| (u64::from(u32::from_be_bytes(*bytes)) * 62) >> 32 == 0)
            .map(|_| Award {
                skill: "Fitness".to_owned(),
                amount: 1.,
                raw: false,
            })
            .collect::<Vec<_>>();
        practice.append_to(&mut awards);
        if awards.is_empty() {
            return Ok(None);
        }
        // Each skill can gain one XP and one level entry. A passive skill
        // can also add a trait. Leave space for the longest path in each
        // family before applying awards to a nearly full body.
        let growth = ["Fitness", "Sprinting", "Strength", "Sneak", "Lightfoot"]
            .iter()
            .filter(|&&skill| awards.iter().any(|a| a.skill == skill))
            .map(|&skill| {
                let extra = match skill {
                    "Fitness" => 2 + "base:out of shape".len(),
                    "Strength" => 2 + "base:strong".len(),
                    _ => 0,
                };
                2 * (6 + skill.len()) + extra
            })
            .sum::<usize>();
        if body.len() + growth > 65536 {
            return Ok(None);
        }
        // These rolls represent awake activity in the interval just
        // closed, even when a sleep transition shares its checkpoint.
        let updated = apply_awards(body, &awards, rates, true)?;
        if updated.body == *body || !self.profile_fits(owner, &updated.body) {
            return Ok(None);
        }
        next.stats[5] = updated.vitals.stats[5];
        *body = updated.body;
        Ok(Some(updated.layout))
    }
}
pub(in crate::server) fn administer(
    prior: &[u8],
    skill: &str,
    amount: f32,
) -> io::Result<(Vec<u8>, f32, u8)> {
    let award = Award {
        skill: skill.to_owned(),
        amount,
        raw: true,
    };
    let u = update(prior, &[award], &Rates::default())?;
    let p = &u.layout.progress;
    Ok((u.body, p.points(skill), p.level(skill)))
}
impl Simulation {
    pub(in crate::server) fn knows_handcraft(
        &self,
        owner: OwnerId,
        link: Connection,
        body: &[u8],
        name: &str,
    ) -> Option<bool> {
        let life = self.lives.get(&owner)?;
        if life.link != link || life.vitals.overall() <= 0. {
            return None;
        }
        let mut list = body.get(life.layout.recipes.clone())?;
        let count = stock::int(&mut list)?;
        let mut known = false;
        for _ in 0..count {
            known |= stock::text(&mut list, 128)? == name.as_bytes();
        }
        list.is_empty().then_some(known)
    }

    // Construct the XP image separately. The caller must preflight the
    // inventory against this exact profile and commit both in one CAS.
    pub(in crate::server) fn prepare_handcraft_xp<'life>(
        &'life mut self,
        who: Identity,
        prior: &[u8],
        recipe: &str,
        xp: &[(String, u32)],
        rates: &Rates,
        defs: &inventory::Definitions,
    ) -> Option<(Vec<u8>, impl FnOnce(&mut Peer) + use<'life>)> {
        let awards: Vec<_> = xp
            .iter()
            .map(|(skill, amount)| Award {
                skill: skill.clone(),
                amount: *amount as f32,
                raw: false,
            })
            .collect();
        let life = self.lives.get_mut(&who.owner)?;
        let next = if awards.is_empty() {
            None
        } else {
            Some(update(prior, &awards, rates).ok()?)
        };
        let mut discovery = None;
        let (mut body, changes) = if let Some(Update {
            mut body,
            mut layout,
            vitals,
            ..
        }) = next
        {
            if let Some(proposal) = learning::propose(defs, &body, &layout, who.online()).ok()? {
                body = proposal.body;
                layout = proposal.layout;
                discovery = Some(proposal.frame);
            }
            let mut f = crate::server::network_frame::PacketKind::PlayerXp.start_packet();
            f.extend(who.online().to_be_bytes());
            f.extend_from_slice(&body[layout.xp.clone()]);
            (body, Some((layout, vitals, f)))
        } else {
            (prior.to_vec(), None)
        };
        let layout = changes.as_ref().map_or(&life.layout, |next| &next.0);
        let history = history::record(&mut body, layout, who.online(), recipe, life.vitals.hours)?;
        Some((body, move |p: &mut Peer| {
            if let Some((layout, mut vitals, frame)) = changes {
                vitals.keep_precision(&life.vitals);
                life.note_awards(&layout, false);
                life.layout = layout;
                life.vitals = vitals;
                p.notify(frame);
            }
            if let Some(frame) = discovery {
                p.notify(frame);
            }
            p.notify(history);
        }))
    }

    pub(in crate::server) fn skills(
        &self,
        owner: OwnerId,
    ) -> Option<impl Iterator<Item = (&'static str, f32, u8)> + '_> {
        let p = &self.lives.get(&owner)?.layout.progress;
        Some(SKILLS.iter().map(move |&k| (k, p.points(k), p.level(k))))
    }
}
impl Host<'_> {
    pub(in crate::server) fn script_checkpoint(
        &mut self,
        snapshot: &mut crate::persistence::runtime::Snapshot,
        image: Vec<u8>,
        changes: BTreeMap<i16, Vec<CharacterChange>>,
    ) -> io::Result<()> {
        self.commit_character_effects(Some((snapshot,image)),changes).map(|_|())
    }
    pub(in crate::server) fn console_xp(
        &mut self, owner:OwnerId, skill:&str, amount:f32, use_rates:bool,
    )->io::Result<bool> {
        let award=Award {skill:skill.to_owned(),amount,raw:!use_rates};
        if !award.valid() {return Ok(false)}
        let Some((p,id))=self.live.iter().find_map(|p| {
            let id=p.active()?;
            (id.owner==owner).then_some((p,id))
        }) else {return Ok(false)};
        let Some(life)=self.survival.lives.get(&owner) else {return Ok(false)};
        if life.link!=p.link || life.vitals.overall()<=0. {return Ok(false)}
        let batch=BTreeMap::from([(id.online(),vec![CharacterChange::Experience(award,true,0)])]);
        self.commit_character_effects(None,batch)
    }
    // The local grant and trusted script path use the same level, discovery,
    // trait, XP and replication transitions. Only scripts replace the VM image.
    fn commit_character_effects(
        &mut self,
        script:Option<(&mut crate::persistence::runtime::Snapshot,Vec<u8>)>,
        changes:BTreeMap<i16,Vec<CharacterChange>>,
    )->io::Result<bool> {
        let mut pending = Vec::new();
        let mut transient = Vec::new();
        let mut auto_drinks = Vec::new();
        let mut wakes = Vec::new();
        let mut schedules = Vec::new();
        for (online, list) in changes {
            let (i, id) = self
                .live
                .iter()
                .enumerate()
                .find_map(|(i, p)| {
                    p.active()
                        .filter(|id| id.online() == online)
                        .map(|id| (i, id))
                })
                .ok_or_else(invalid)?;
            let life = self.survival.lives.get(&id.owner).ok_or_else(invalid)?;
            if life.link != self.live[i].link {
                return Err(invalid());
            }
            let prior = &self.world.records[&id.owner]
                .profile
                .as_ref()
                .ok_or_else(invalid)?
                .body;
            if let Some(enabled) = list.iter().rev().find_map(|change| match change {
                CharacterChange::AutoDrink(value) => Some(*value),
                _ => None,
            }) {
                auto_drinks.push((id.owner, enabled));
            }
            if list.iter().any(|change| matches!(change,
                CharacterChange::Bookmark(..) | CharacterChange::Study(..)
            )) {
                let items = self.world.owned_items(id.owner).ok_or_else(invalid)?;
                let mut books = self.survival.study_books(id.owner, prior, &items).ok_or_else(invalid)?;
                if !list.iter().all(|entry| reading::StudyBook::authorize(&mut books, entry)) {
                    return Err(invalid());
                }
            }
            let mut next = apply_changes(prior, list, &self.rates, script.is_none(), Some(&life.vitals))?;
            if next.force_awake && life.pose.asleep() {
                wakes.push(id.owner);
            }
            if let Some(hour) = next.wake_time {
                if !life.pose.asleep() {
                    return Err(invalid());
                }
                let now = self.world.clock.age_seconds();
                schedules.push((id.owner, super::rest::WakeTarget::schedule(hour, now)));
            }
            if next.body != *prior {
                if !self.world.profile_fits(id.owner, &next.body) {
                    if script.is_none() {return Ok(false)}
                    return Err(invalid());
                }
                let xp_changed = next.body[next.layout.xp.clone()] != prior[life.layout.xp.clone()];
                let mut extra = Vec::new();
                if xp_changed && let Some(proposal) = learning::propose(
                    &self.world.pack.items,
                    &next.body,
                    &next.layout,
                    id.online(),
                )? && self.world.profile_fits(id.owner, &proposal.body)
                {
                    next.body = proposal.body;
                    next.layout = proposal.layout;
                    extra.push(proposal.frame);
                }
                if next.layout.damage_fields(&next.body) != life.layout.damage_fields(prior) {
                    let maximum = next.layout.max_weight(&next.body, &next.vitals);
                    if let Some(frame) = next.layout.injuries_frame(
                        &self.world, id.owner, online, &next.body, &next.vitals, self.climate.surface.channels[1],
                    ) {
                        extra.push(frame);
                    }
                    extra.push(next.layout.damage_frame(&next.body, online, maximum, life.corpse_rate));
                }
                let tail = &next.body[next.layout.craft_history..];
                if tail != &prior[life.layout.craft_history..] {
                    extra.push(history::script_frame(online, tail).ok_or_else(invalid)?);
                }
                let fields = &next.body[next.layout.fitness.clone()];
                if fields != &prior[life.layout.fitness.clone()] {
                    let mut frame = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
                    frame.extend(online.to_be_bytes());
                    frame.push(32);
                    frame.extend(fields);
                    extra.push(frame);
                }
                pending.push((i, id, next, xp_changed, extra));
            } else {
                // Weight flags, sub-f32 weight, fractional symptom timers
                // and the antidepressant delta have no independent save slots.
                let v = &next.vitals;
                transient.push((i, id, v.weight, v.trend, v.cold.sneeze, v.depress_delta,
                    v.recovery, v.moodle_sample, v.edible_buff_timer));
            }
        }
        let updates=pending.iter().map(|(_,id,u,_,_)| {
            let prior=&self.world.records[&id.owner].profile.as_ref().unwrap().body;
            (id.owner,prior.as_slice(),u.body.as_slice())
        });
        if let Some((snapshot,image))=script {
            snapshot.save_with_characters(self.world.app.store(),image,updates)?;
        } else {
            // One full profile update can send traits, XP, two stats, health
            // and the staged discovery/field frames. Others receive perks.
            if let Some((index,_,_,xp,extra))=pending.first() {
                for (i,p) in self.live.iter().enumerate() {
                    if p.active().is_none() {continue}
                    let needed=if i==*index {5+extra.len()} else {usize::from(*xp)};
                    if needed>0 && (p.overflow || p.out.len()+needed>crate::server::MAX_NOTIFICATIONS) {
                        return Ok(false)
                    }
                }
            }
            self.world.app.store().update_characters(updates).map_err(io::Error::other)?;
        }
        for (owner, enabled) in auto_drinks {
            self.survival.lives.get_mut(&owner).unwrap().auto_drink = enabled;
        }
        for owner in wakes {
            // Keep the old pose through settlement. commit_lives
            // retires this flag after publishing the profile CAS.
            self.survival.lives.get_mut(&owner).unwrap().force_awake = true;
        }
        for (owner, target) in schedules {
            self.survival.lives.get_mut(&owner).unwrap().wake_target = target;
        }
        for (i, id, kg, trend, sneeze, delta, recovery, sample, edible_buff_timer) in transient {
            let vitals = &mut self.survival.lives.get_mut(&id.owner).unwrap().vitals;
            vitals.weight = kg;
            vitals.trend = trend;
            vitals.cold.sneeze = sneeze;
            vitals.recovery = recovery;
            vitals.moodle_sample = sample;
            vitals.edible_buff_timer = edible_buff_timer;
            if vitals.depress_delta != delta {
                vitals.depress_delta = delta;
                self.live[i].notify(vitals.effects_frame(id.online()));
            }
        }
        for (i, id, u, xp_changed, extra) in pending {
            let record = self
                .world
                .records
                .get_mut(&id.owner)
                .unwrap()
                .profile
                .as_mut()
                .unwrap();
            let life = self.survival.lives.get_mut(&id.owner).unwrap();
            let health_changed = life.vitals.health != u.vitals.health;
            let traits_changed = life.layout.progress.traits != u.layout.progress.traits;
            for notice in u.notices {
                if !notice.loaded && notice.after > notice.before {
                    life.earned_level(notice.skill);
                }
                if let Some(out) = &mut life.notices {
                    out.push(notice);
                }
            }
            record.body = u.body;
            life.layout = u.layout;
            life.vitals = u.vitals;
            if traits_changed {
                let header = &life.layout.progress.header;
                let mut frame = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
                frame.extend(id.online().to_be_bytes());
                frame.push(2);
                frame.extend(&header[..header.len() - 12]);
                self.live[i].notify(frame);
            }
            if xp_changed {
                let mut frame = crate::server::network_frame::PacketKind::PlayerXp.start_packet();
                frame.extend(id.online().to_be_bytes());
                frame.extend(&record.body[life.layout.xp.clone()]);
                self.live[i].notify(frame);
            }
            for frame in extra {
                self.live[i].notify(frame);
            }
            life.frames(&record.body, &mut self.live[i], true, health_changed);
            if xp_changed && let Some(perks) = self.survival.perks(id) {
                self.broadcast(i, &perks);
            }
        }
        Ok(true)
    }
}
impl Host<'_> {
    pub(super) fn send_perk_halos(&mut self) {
        let texts = self.world.pack.assets.settings.translations.as_deref();
        for p in &mut self.live {
            let Some(id) = p.active() else { continue };
            let Some(life) = self.survival.lives.get_mut(&id.owner) else { continue };
            if life.link != p.link || life.perk_halos.is_empty() { continue; }
            // Keep cosmetic lines below the normal frame budget,
            // leaving capacity for authoritative corrections.
            let room = (crate::server::MAX_NOTIFICATIONS / 2).saturating_sub(p.out.len());
            let n = room.min(life.perk_halos.len());
            for skill in life.perk_halos.drain(..n) {
                p.notify(perk_halo(id.online(), skill, texts));
            }
        }
    }
}
