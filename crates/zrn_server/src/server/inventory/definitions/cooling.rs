//! A changed compartment directory must never silently reindex an existing save.
use super::*;

impl Definitions {
    pub(super) fn bind_melted_food(&mut self) {
        let mut excluded = Vec::new();
        for (&id, source) in &self.entries {
            let Some(food) = source.food else { continue };
            let Some(target) = food.melt else { continue };
            let Some((_, d)) = self.loot_item(target) else {
                excluded.push(id);
                continue;
            };
            // ReplaceOnRotten also crystallizes sugar beet syrup in its pot.
            // The destination keeps the signed vessel while losing shelf expiry.
            let sugar = self.stock_loot && source.name == "SugarBeetSyrupPot"
                && target == "Base.SugarBeetSugarPot" && d.name == "SugarBeetSugarPot"
                && food.sugar_pot(true) && d.food.is_some_and(|f| f.sugar_pot(false));
            if !(food.good_frozen || sugar)
                || food.rotten >= 1_000_000_000
                || !d.simple
                || d.weight != source.weight
                || d.food
                    .is_none_or(|f| f.melt.is_some() || f.canned || f.base != food.base)
            {
                excluded.push(id);
            }
        }
        for id in excluded {
            if let Some(d) = self.entries.remove(&id) {
                self.names.remove(&d.name);
            }
        }
    }
}

pub(in crate::server::inventory) struct Selection {
    pub(super) digest: [u8; 32],
    fridge: bool,
    freezer: bool,
    stove: bool,
    microwave: bool,
}
impl Selection {
    pub(super) fn load(dir: &Path, foods: bool) -> io::Result<Option<Self>> {
        let path = dir.join("refrigeration.txt");
        if !path.try_exists()? {
            return Ok(None);
        }
        let mut text = String::new();
        std::fs::File::open(path)?
            .take(101)
            .read_to_string(&mut text)?;
        let mut lines = text.lines();
        if !foods || text.len() > 100 || lines.next() != Some("PZ-COLD-251.1") {
            return Err(invalid());
        }
        let mut selection = Self {
            digest: ring::digest::digest(&SHA256, text.as_bytes())
                .as_ref()
                .try_into()
                .unwrap(),
            fridge: false,
            freezer: false,
            stove: false,
            microwave: false,
        };
        for line in lines {
            match line {
                "fridge" if !selection.fridge => selection.fridge = true,
                "freezer" if !selection.freezer => selection.freezer = true,
                "stove" if !selection.stove => selection.stove = true,
                "microwave" if !selection.microwave => selection.microwave = true,
                _ => return Err(invalid()),
            }
        }
        if !selection.fridge && !selection.freezer && !selection.ovens() {
            return Err(invalid());
        }
        Ok(Some(selection))
    }
    pub(super) fn ovens(&self) -> bool {
        self.stove || self.microwave
    }
    pub(in crate::server::inventory) fn accepts(&self, kind: &str) -> bool {
        match kind {
            "fridge" => self.fridge,
            "freezer" => self.freezer,
            "stove" => self.stove,
            "microwave" => self.microwave,
            _ => false,
        }
    }
}
