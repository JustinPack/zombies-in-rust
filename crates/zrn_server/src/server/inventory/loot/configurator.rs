//! Picker symbols are shared across zones, rooms and container kinds. The
//! numbers are process-local comparisons only. Durable receipts use procedure
//! ordinals and world dictionary IDs, never these labels or iteration order.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Label(u32);

#[derive(Default)]
pub(super) struct Configurator {
    ids: HashMap<Arc<str>, Label>,
    names: Vec<Arc<str>>,
}

impl Configurator {
    pub(super) fn register(&mut self, name: &str) -> Label {
        if let Some(id) = self.lookup(name) {
            return id;
        }
        // Each signed source has a finite byte limit well below u32::MAX.
        let id = Label(self.names.len() as u32);
        let name: Arc<str> = Arc::from(name);
        self.names.push(name.clone());
        self.ids.insert(name, id);
        id
    }
    pub(super) fn register_zone(&mut self, s: &str) -> Option<Label> {
        (!s.trim().is_empty()).then(|| self.register(s))
    }
    pub(super) fn lookup(&self, name: &str) -> Option<Label> {
        self.ids.get(name).copied()
    }
    pub(super) fn resolve(&self, id: Label) -> &str {
        &self.names[id.0 as usize]
    }
    pub(super) fn selectors(&self, text: &str) -> Vec<Label> {
        let mut result: Vec<_> = text.split(';').filter_map(|s| self.lookup(s)).collect();
        result.sort_unstable();
        result.dedup();
        result
    }
    pub(super) fn preprocess(&mut self, rooms: &terrain::RoomGeometry, defs: &Definitions) {
        for name in rooms.loot_room_names() {
            self.register(name);
        }
        for (_, d) in defs.scripts() {
            if d.family == "container" {
                self.register(&d.name);
            }
        }
        for name in [
            "TruckBed",
            "TruckBedOpen",
            "SeatFrontLeft",
            "SeatFrontRight",
            "SeatMiddleLeft",
            "SeatMiddleRight",
            "SeatRearLeft",
            "SeatRearRight",
            "GloveBox",
            "freezer",
            "all",
            "other",
        ] {
            self.register(name);
        }
    }
    // Keep the sprite namespace separate even when names overlap.
    pub(super) fn sprite(sprites: Option<&HashMap<String, u32>>, name: &str) -> Option<u32> {
        sprites?
            .get(name)
            .copied()
            .filter(|&id| id <= i32::MAX as u32)
    }
}
