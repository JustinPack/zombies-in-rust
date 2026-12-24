//! Count committed physical creations, including later-consumed and nested
//! items. Recovery already validates every creation against one receipt.
use super::*;

#[derive(Default)]
pub(super) struct Spawns(BTreeMap<u16, i32>);

impl Spawns {
    pub(super) fn record(&mut self, registry: u16) {
        let count = self.0.entry(registry).or_default();
        *count = count.saturating_add(1);
    }
}

#[derive(Default)]
struct Totals<'a> {
    label: &'a str,
    values: BTreeMap<String, i32>,
}

impl Totals<'_> {
    fn adjust(&mut self, key: String, amount: i32) {
        let value = self.values.entry(key).or_default();
        *value = value.saturating_add(amount);
    }

    fn get(&self, key: &str) -> i32 {
        self.values.get(key).copied().unwrap_or(0)
    }

    fn print(&self, order: &str) -> bool {
        let mut rows: Vec<_> = self.values.iter().collect();
        match order {
            "key" => {}
            // Stable order gives equal counts a deterministic key tie-break.
            "count" => rows.sort_by_key(|(_, n)| std::cmp::Reverse(**n)),
            _ => return false,
        }
        println!("[{}] {} entries", self.label, rows.len());
        for (key, value) in rows {
            println!("{key} = {value}");
        }
        true
    }
}

impl Storage {
    // Resolve presentation names only for local requests. A room may span
    // many squares and a single type can contribute to many distinct rolls.
    pub(in crate::server) fn spawn_counts(&self, w: &WorldHost<'_>, args: &[&str]) -> bool {
        let mut totals = Totals::default();
        match args.first().copied() {
            Some("items") => {
                totals.label = "Item Spawns";
                for (&id, &count) in &self.spawns.0 {
                    let Some(d) = w.pack.items.loot_definition(id) else {
                        return false;
                    };
                    totals.adjust(format!("Base.{}", d.name), count);
                }
            }
            Some("containers") => {
                totals.label = "Container Rolls";
                for site in &self.sites {
                    let Some(source) = site.distribution else {
                        continue;
                    };
                    if !site.rolled || site.corpse.as_ref().is_some_and(|body| body.skeleton) {
                        continue;
                    }
                    let Some(progress) = site.progress(&w.controls) else {
                        return false;
                    };
                    // Untouched furniture has no receipt. A recorded zero
                    // draw still counts. Skipped intervals do not advance draws.
                    if w.controls.get(site.exploration()).is_none() {
                        continue;
                    }
                    let label = if site.corpse.is_some() {
                        // The admitted subset has no named outfit.
                        "Zombie/null".to_owned()
                    } else {
                        let room = source
                            .room
                            .and_then(|id| w.pack.room_geometry.room_name(id))
                            .unwrap_or("all");
                        let room = if room.is_empty() { "unknown" } else { room };
                        format!("{room}/{}", source.kind)
                    };
                    totals.adjust(label, progress.draws as i32 + 1);
                }
            }
            _ => return false,
        }
        match &args[1..] {
            [] => totals.print("key"),
            [order] => totals.print(order),
            ["get", key] => {
                println!("{}", totals.get(key));
                true
            }
            _ => false,
        }
    }
}
