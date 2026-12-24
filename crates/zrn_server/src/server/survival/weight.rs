//! Nutrition stores weight as a double in memory and a float on disk.
//! Reconcile its five mutually exclusive traits at the nominal dedicated
//! server cadence, independently of save requests and packet frequency.
use super::*;

pub(super) const INTERVAL_MS: u64 = 2000 * 100;

// These are the direction flags of the last active Nutrition.updateWeight.
// The save image stores weight but not the flags. A meal can change calories
// before the next update, so do not infer these flags from a later snapshot.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Trend(pub(super) [bool; 3]);

pub(super) const TRAITS: &[&str] = &[
    "emaciated", "very underweight", "underweight", "overweight", "obese",
];
impl Vitals {
    pub(super) fn set_weight(&mut self, kg: f64, multiplier: f32) {
        self.weight = kg;
        if kg < 35. {
            self.weight = 35.;
            self.reduce(self.recovery.severe_loss * multiplier);
        }
    }
}

impl Simulation {
    pub(in crate::server) fn nutrition_flags(&self, owner: OwnerId) -> Option<[bool; 5]> {
        let life = self.lives.get(&owner)?;
        let [up, rapid, down] = life.vitals.trend.0;
        let progress = &life.layout.progress;
        Some([
            up,
            rapid,
            down,
            progress.weight_trouble(),
            progress.fitness_allowed(progress.level("Fitness")),
        ])
    }
}

pub(in crate::server) fn category(weight: f64) -> Option<&'static str> {
    if weight <= 50. {
        Some("emaciated")
    } else if weight <= 65. {
        Some("very underweight")
    } else if weight <= 75. {
        Some("underweight")
    } else if weight < 85. {
        None
    } else if weight < 100. {
        Some("overweight")
    } else {
        Some("obese")
    }
}

impl progression::Progress {
    fn severe_weight(&self) -> bool {
        self.has_trait("emaciated") || self.has_trait("very underweight") || self.has_trait("obese")
    }
    fn weight_trouble(&self) -> bool {
        // The stock weight-trouble check at nine includes Overweight but
        // does not include the ordinary Underweight trait.
        self.severe_weight() || self.has_trait("overweight")
    }
    pub(super) fn fitness_allowed(&self, level: u8) -> bool {
        match level {
            0..=5 => true,
            6..=8 => !self.severe_weight(),
            _ => !self.weight_trouble(),
        }
    }
}

pub(super) struct Change {
    pub layout: Layout,
    pub frame: Vec<u8>,
}

impl WorldHost<'_> {
    pub(super) fn stage_weight(
        &self,
        id: Identity,
        layout: &Layout,
        body: &mut Vec<u8>,
        weight: f64,
    ) -> io::Result<Option<Change>> {
        let wanted = category(weight);
        let mut input = body.get(layout.xp.clone()).ok_or_else(invalid)?;
        let Some(table) = progression::traits::group_table(&mut input, TRAITS, wanted)?
        else {
            return Ok(None);
        };
        let original = layout.xp.start..layout.xp.end - input.len();
        if body[original.clone()] == table {
            return Ok(None);
        }
        let mut updated = body.clone();
        updated.splice(original, table.iter().copied());
        // Defer a category change under capacity pressure. The current
        // nutritional state can still commit without losing existing gear.
        if !self.profile_fits(id.owner, &updated) {
            return Ok(None);
        }
        let (layout, _) = load(&updated)?;
        let mut frame = crate::server::network_frame::PacketKind::SyncPlayerFields.start_packet();
        frame.extend(id.online().to_be_bytes());
        frame.push(2); // PF_Traits resets the list, so publish every entry.
        frame.extend(table);
        *body = updated;
        Ok(Some(Change { layout, frame }))
    }
}
