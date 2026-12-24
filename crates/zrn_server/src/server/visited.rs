//! Stock uses one explored map per account. Store only touched cells and
//! expand the client's packed two-bit grid for its own fifth lobby reply.
use super::*;
use miniz_oxide::deflate::compress_to_vec_zlib;
use std::{collections::BTreeMap, sync::OnceLock};

// IsoWorld.init resets the client and fresh dedicated world to these
// inclusive cell bounds. The supported vanilla map is inside that grid.
const MIN_CELL: i32 = -250;
const CELLS: i32 = 501;
const SPAN: usize = CELLS as usize * 8 / 4;
const LENGTH: usize = SPAN * CELLS as usize * 8;
// Includes the border halo of the bound lot cells. Do not permit a
// sparse control to request an arbitrary expansion on the next login.
const MAX_CELLS: usize = 512;
type Cells = BTreeMap<i32, u64>;

#[derive(Default)]
struct History {
    cells: Cells,
    encoded: Option<Vec<u8>>,
}
pub(super) struct Visits {
    enabled: bool,
    players: HashMap<OwnerId, History>,
}

fn normalized(square: i32) -> i32 {
    (square - MIN_CELL * 256).clamp(0, CELLS * 256 - 1)
}
fn unit(square: i32, upper: bool) -> i32 {
    let u = square / 32;
    // The upper-edge check in WorldMapVisited.coordToUnit uses the
    // quotient, including at each 32-unit boundary.
    u - i32::from(upper && u % 32 == 0)
}
fn footprint((x, y, _): (i32, i32, i32)) -> Cells {
    let mut out = Cells::new();
    let (left, right) = (normalized(x - 25), normalized(x + 25));
    let (top, bottom) = (normalized(y - 25), normalized(y + 25));
    if left == right || top == bottom {
        return out;
    }
    for row in unit(top, false)..=unit(bottom, true) {
        for col in unit(left, false)..=unit(right, true) {
            let cell = row / 8 * CELLS + col / 8;
            let bit = (row % 8) * 8 + col % 8;
            *out.entry(cell).or_default() |= 1u64 << bit;
        }
    }
    out
}

fn compressed(cells: &Cells) -> Vec<u8> {
    let mut bytes = vec![0u8; LENGTH];
    for (&cell, &mask) in cells {
        let top = (cell / CELLS) as usize * 8;
        let left = (cell % CELLS) as usize * 8;
        let mut remaining = mask;
        while remaining != 0 {
            let bit = remaining.trailing_zeros() as usize;
            let (x, y) = (left + bit % 8, top + bit / 8);
            bytes[y * SPAN + x / 4] |= 3 << ((x % 4) * 2); // visited and known
            remaining &= remaining - 1;
        }
    }
    let body = compress_to_vec_zlib(&bytes, 6);
    let mut out = (LENGTH as u32).to_be_bytes().to_vec();
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}
impl Visits {
    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }
    pub(super) fn open(
        assets: &Assets,
        controls: &Controls,
        records: &HashMap<OwnerId, Record>,
    ) -> io::Result<Self> {
        let result = Self {
            enabled: assets.fresh_visits(),
            players: HashMap::new(),
        };
        let mut counts = HashMap::<OwnerId, usize>::new();
        for (key @ Control(kind, principal, cell), value) in controls.entries() {
            if kind != 116 {
                continue;
            }
            let owner = OwnerId(principal as u64);
            // Each committed revision added at least one unit. A zero
            // mask or a later revision cannot come from ordinary travel.
            if !result.enabled
                || principal <= 0
                || !records.get(&owner).is_some_and(|r| r.profile.is_some())
                || !(0..CELLS * CELLS).contains(&cell)
                || !(1..=i64::from(value.count_ones())).contains(&controls.revision(key))
            {
                return Err(io::Error::other("invalid visited map control"));
            }
            let count = counts.entry(owner).or_default();
            *count += 1;
            if *count > MAX_CELLS {
                return Err(io::Error::other("visited map exceeds cell budget"));
            }
        }
        Ok(result)
    }
    pub(super) fn disconnect(&mut self, owner: OwnerId, remaining: &[Peer]) {
        if !remaining
            .iter()
            .any(|p| p.id.is_some_and(|id| id.owner == owner))
        {
            self.players.remove(&owner);
        }
    }
    pub(super) fn send_visits(
        &mut self,
        assets: &Assets,
        controls: &Controls,
        peer: &mut Peer,
    ) -> bool {
        if !self.enabled {
            return assets.lobby_file(5, peer);
        }
        let Some(id) = peer.id else { return false };
        static EMPTY: OnceLock<Vec<u8>> = OnceLock::new();
        let history = self.players.entry(id.owner).or_insert_with(|| History {
            cells: controls.visited(id.owner.0 as i32).collect(),
            encoded: None,
        });
        let image = if !history.cells.is_empty() {
            history
                .encoded
                .get_or_insert_with(|| compressed(&history.cells))
                .as_slice()
        } else {
            EMPTY.get_or_init(|| compressed(&Cells::new())).as_slice()
        };
        assets.visit_parts(peer, image)
    }
}

impl Host<'_> {
    // One batched write at most per observation interval. Never use a
    // client prediction, requested terrain or stale saved location.
    pub(super) fn observe_visits(&mut self) -> io::Result<()> {
        let w = &mut self.world;
        if !w.visits.enabled {
            return Ok(());
        }
        let mut edits = BTreeMap::new();
        for p in &self.live {
            let Some((id, pos, _)) = w.viewer(p) else {
                continue;
            };
            if p.file != 5
                || p.overflow
                || self.survival.sleeping(id.owner)
                || !self
                    .survival
                    .summary(id.owner)
                    .is_some_and(|(_, health)| health > 0.)
            {
                continue;
            }
            let Some(seen) = w.visits.players.get(&id.owner) else {
                continue;
            };
            let mut count = seen.cells.len();
            for (cell, bits) in footprint(pos.tile()) {
                let key = Control(116, id.owner.0 as i32, cell);
                let before = w.controls.get(key).unwrap_or_default() as u64;
                if before & bits == bits {
                    continue;
                }
                if before == 0 {
                    if count == MAX_CELLS {
                        continue;
                    }
                    count += 1;
                }
                edits.insert(key, (before | bits) as i64);
            }
        }
        if edits.is_empty() {
            return Ok(());
        }
        let edits: Vec<_> = edits.into_iter().collect();
        if w.controls.try_set_many(w.app.store(), &edits)? {
            for (Control(_, principal, cell), bits) in edits {
                let history = w
                    .visits
                    .players
                    .entry(OwnerId(principal as u64))
                    .or_default();
                history.cells.insert(cell, bits as u64);
                history.encoded = None;
            }
        }
        Ok(())
    }
}
