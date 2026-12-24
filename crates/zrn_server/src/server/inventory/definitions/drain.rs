//! Pinned, component-free drainable scripts. A charge is an integer count.
//! UseDelta is the fraction per charge, not the reciprocal of a rounded count.
use super::*;

#[derive(Clone, Copy)]
pub(in crate::server) struct Drain {
    pub delta: f32,
    pub alcohol_power: f32,
    fatigue_change: Option<f32>,
    stress_change: Option<f32>,
    pub empty: f32,
    pub replacement: Option<u16>,
    replacement_weight: Option<u32>,
    pub keep: bool,
    pub equip: bool,
    pub cant_eat: bool,
    pub(super) towel: bool,
    pub use_world_item: bool,
    pub switch: bool,
    pub consolidate: bool,
    pub ticks: i32,
    pub strength: f32,
    pub distance: i32,
    pub cone: bool,
    pub dot: f32,
}

impl Default for Drain {
    fn default() -> Self {
        Self {
            delta: 0.03125,
            alcohol_power: 0.,
            fatigue_change: None,
            stress_change: None,
            empty: 0.,
            replacement: None,
            replacement_weight: None,
            keep: false,
            equip: true,
            cant_eat: false,
            towel: false,
            use_world_item: false,
            switch: false,
            consolidate: true,
            ticks: 30,
            strength: 0.,
            distance: 0,
            cone: false,
            dot: 0.96,
        }
    }
}

impl Drain {
    pub(super) fn field(&mut self, key: &str, value: &str) -> Option<()> {
        let yes = value.eq_ignore_ascii_case("true");
        match key {
            "ItemType" if value == "base:drainable" => (),
            "UseDelta" => self.delta = value.parse().ok()?,
            "AlcoholPower" => self.alcohol_power = value.parse().ok()?,
            "fatigueChange" => self.fatigue_change = Some(value.parse::<f32>().ok()? / 100.),
            "StressChange" => self.stress_change = Some(value.parse::<f32>().ok()? / 100.),
            "WeightEmpty" => self.empty = value.parse().ok()?,
            "KeepOnDeplete" => self.keep = yes,
            "DisappearOnUse" => self.keep = !yes,
            "UseWhileEquipped" => self.equip = yes,
            "UseWorldItem" => self.use_world_item = yes,
            "ticksPerEquipUse" => self.ticks = value.parse().ok()?,
            "ActivatedItem" => self.switch = yes,
            "cantBeConsolided" => self.consolidate = !yes,
            "LightStrength" => self.strength = value.parse().ok()?,
            "LightDistance" => self.distance = value.parse().ok()?,
            "TorchCone" => self.cone = yes,
            "TorchDot" => self.dot = value.parse().ok()?,
            "Weight"
            | "Icon"
            | "WorldStaticModel"
            | "StaticModel"
            | "StaticModelOn"
            | "SoundMap"
            | "MetalValue"
            | "Tooltip"
            | "Researchablerecipes"
            | "SurvivalGear"
            | "secondaryAnimMask"
            | "primaryAnimMask"
            | "PourType"
            | "ConsolidateOption"
            | "DoubleClickRecipe"
            | "FireFuelRatio"
            | "CustomContextMenu"
            | "Medical"
            | "AttachmentType"
            | "EquipSound"
            | "UnequipSound"
            | "ScaleWorldIcon"
            | "MakeUpType"
            | "AnimalFeedType"
            | "ReplaceInSecondHand"
            | "ReplaceInPrimaryHand"
            | "IconColorMask" => (),
            // Unknown initializers, fluids, edible spices, callbacks, ticking
            // while unequipped and unknown components retain the original body.
            _ => return None,
        }
        Some(())
    }
    pub(super) fn supported(self, name: &str, stock: bool) -> bool {
        (1..=100_000).contains(&self.max_uses())
            && (0.0..=500.).contains(&self.empty)
            && (!self.equip || self.switch || stock && name == "Bullhorn"
                && !self.keep && self.max_uses() == 32 && !self.consolidate)
            && (!self.cant_eat || stock && name == "AnimalMilkPowder"
                && !self.equip && !self.switch && self.max_uses() == 20)
    }
    // These script fields have a paired consumer only on the canonical
    // vitamin entry. All other unsupported modifier scripts stay opaque.
    pub(super) fn modifiers_allowed(self, name: &str, loot: bool) -> bool {
        if name == "PillsVitamins" {
            loot && self.vitamins().is_some() && self.max_uses() == 5 && !self.keep && !self.equip
        } else {
            self.fatigue_change.is_none() && self.stress_change.is_none()
        }
    }
    pub(in crate::server) fn vitamins(self) -> Option<[f32; 2]> {
        let fatigue = self.fatigue_change?;
        let stress = self.stress_change?;
        ((-1.0..0.).contains(&fatigue) && (0.0..=1.).contains(&stress)).then_some([fatigue, stress])
    }
    pub fn max_uses(self) -> i32 {
        (1.0_f32 / self.delta).floor() as i32
    }
    pub fn fraction(self, uses: i32) -> f32 {
        uses as f32 * self.delta
    }
    // Direct setters round by the per-use fraction. Copying from
    // another item scales by its integer maximum and truncates.
    pub fn uses_from_fraction(self, amount: f32) -> i32 {
        (amount.clamp(0., 1.) / self.delta).round() as i32
    }
    pub fn uses_from_item(self, uses: i32, maximum: i32) -> i32 {
        (uses as f32 / maximum as f32 * self.max_uses() as f32) as i32
    }
    pub fn custom_mass(self, full: u32, uses: i32) -> Option<f32> {
        let fraction = self.fraction(uses);
        let full = full as f32 / 1000.;
        if self.replacement.is_some() && fraction >= 1. {
            return Some(full);
        }
        let empty = if self.empty != 0. {
            self.empty
        } else {
            self.replacement_weight? as f32 / 1000.
        };
        Some((full - empty) * fraction + empty)
    }
    pub fn mass(self, full: u32, uses: i32) -> u32 {
        self.custom_mass(full, uses)
            .map_or(full, |m| (m * 1000.).round() as u32)
    }
    pub(super) fn valid_save(self, flags: u32, uses: i32, active: bool) -> bool {
        (0..=self.max_uses()).contains(&uses)
            && (!active || self.switch && uses > 0)
            && flags & !(2 | 4 | 8 | 64 | 128 | 8192 | 16384 | 2097152 | 33554432) == 0
            && matches!(flags & 72, 0 | 72)
    }
    pub(super) fn initialize(self, full: u32, data: &mut Vec<u8>) {
        let uses = self.max_uses();
        if uses != 1 {
            data[7] |= 1;
            data.splice(8..8, uses.to_be_bytes());
        }
        if let Some(weight) = self.custom_mass(full, uses) {
            data.extend(0x0200_2080u32.to_be_bytes());
            data.extend(weight.to_be_bytes());
        } else {
            data.extend(0x0200_2000u32.to_be_bytes());
        }
        // Item.InstanceItem assigns the script's default wet cooldown (zero).
        data.extend(0f32.to_be_bytes());
    }
}

impl Definitions {
    // Resolve against active registry entries after dictionary binding. A
    // missing, component-bearing or chained output cannot become free loot.
    pub(super) fn resolve_replacements(&mut self) -> io::Result<()> {
        let mut targets = Vec::new();
        for (&id, def) in &self.entries {
            if let Some(name) = &def.replacement {
                let name = crate::server::strings::qualify("Base", name);
                let target = self.loot_item(&name).and_then(|(reg, d)| {
                    let towel = self.stock_loot && !def.hidden && !d.hidden
                        && d.family == "normal" && def.family == "drainable"
                        && def.simple && def.weight == 300 && def.maximum == d.maximum
                        && def.drain.is_some_and(|drain| drain.delta == 0.1
                            && !drain.equip && !drain.switch && !drain.consolidate
                            && !drain.keep && drain.max_uses() == 10)
                        && matches!((def.name.as_str(), d.name.as_str()),
                            ("BathTowel", "BathTowelWet") | ("DishCloth", "DishClothWet"));
                    let native = matches!(d.family, "normal" | "container")
                        && d.simple && self.create_item(reg, 1, None).is_some();
                // A component-bearing bucket is not a plain item.
                // Admit a signed empty replacement only if the normal
                // direct factory can reproduce its zero-fill body.
                let vessel = self.stock_loot && !d.hidden && d.family == "normal"
                    && matches!(d.name.as_str(), "Bucket" | "BucketCarved"
                        | "PaintbucketEmpty" | "CeramicCrucible" | "CeramicCrucibleSmall")
                    && self.fluid_data(reg, 1, d.maximum, 0, false, None)
                        .and_then(|body| self.describe(&body))
                        .is_some_and(|state| state.weight == d.weight
                            && state.fluid.is_some_and(|f| f.amount == 0.));
                (native || vessel || towel).then_some((reg, d.weight, towel))
                });
                targets.push((id, target));
            }
        }
        for (id, target) in targets {
            if let Some((reg, weight, towel)) = target {
                let item = self.entries.get_mut(&id).ok_or_else(invalid)?;
                let drain = item.drain.as_mut().ok_or_else(invalid)?;
                drain.towel = towel;
                drain.replacement = Some(reg);
                drain.replacement_weight = Some(weight);
            } else if let Some(d) = self.entries.remove(&id) {
                self.names.remove(&d.name);
            }
        }
        if !self.entries.values().any(|d| d.drain.is_some()) {
            return Err(invalid());
        }
        Ok(())
    }
}
