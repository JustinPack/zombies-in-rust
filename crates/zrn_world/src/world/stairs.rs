//! Verified straight stair flights. A tread has an integer terrain floor and
//! an apparent height; a prediction can describe the latter, never set it.
use super::{Direction, HashMap, Tile, World};

// Import-only tags. The upper three bits of a navigation byte encode
// flat, N B/M/T, W B/M/T or a high landing. A landing may serve both axes;
// the adjacent lower top must agree before descending in either direction.
const LANDING: u8 = 7;
#[derive(Default)]
pub(super) struct Stairs(pub(super) HashMap<Tile, u8>);
fn tread(tag: u8) -> Option<(Direction, usize)> {
    match tag {
        1..=3 => Some((Direction::North, usize::from(tag - 1))),
        4..=6 => Some((Direction::West, usize::from(tag - 4))),
        _ => None,
    }
}

impl World {
    // The compiler has matched B/M/T, cleared both landings and checked
    // walls. Treads were withheld from the flat graph, so there is no
    // sideways shortcut or same-floor exit straight through the top.
    pub fn install_stairs(&mut self, bottom: Tile, up: Direction) -> bool {
        if !matches!(up, Direction::North | Direction::West) {
            return false;
        }
        let (dx, dy) = up.delta();
        let at = |n: i32| {
            (
                bottom.0 + dx * n,
                bottom.1 + dy * n,
                bottom.2 + i32::from(n == 3),
            )
        };
        let low = at(-1);
        let high = at(3);
        if [low, high]
            .into_iter()
            .any(|p| !self.tile_exists(p.0, p.1, p.2) || self.on_stairs(p))
            || (0..3).map(at).any(|p| self.tile_exists(p.0, p.1, p.2))
        {
            return false;
        }
        for n in 0..3 {
            let t = at(n);
            self.declare_tile(t.0, t.1, t.2);
            let first = if up == Direction::North { 1 } else { 4 };
            self.terrain.stairs.0.insert(t, first + n as u8);
            let prev = at(n - 1);
            self.set_edge_open(prev.0, prev.1, prev.2, up, true);
            self.set_edge_open(t.0, t.1, t.2, up.opposite(), true);
        }
        self.terrain.stairs.0.insert(high, LANDING);
        true
    }
    fn stair_tag(&self, t: Tile) -> u8 {
        self.terrain
            .stairs
            .0
            .get(&t)
            .copied()
            .unwrap_or_else(|| self.ground(t.0, t.1, t.2).unwrap_or(0) >> 5)
    }
    fn stair_transition(&self, from: Tile, dir: Direction) -> Option<Tile> {
        let tag = self.stair_tag(from);
        let (dx, dy) = dir.delta();
        if tag == LANDING && matches!(dir, Direction::South | Direction::East) {
            let top = (
                from.0.checked_add(dx)?,
                from.1.checked_add(dy)?,
                from.2.checked_sub(1)?,
            );
            return (tread(self.stair_tag(top)) == Some((dir.opposite(), 2))).then_some(top);
        }
        if tread(tag) != Some((dir, 2)) {
            return None;
        }
        let high = (
            from.0.checked_add(dx)?,
            from.1.checked_add(dy)?,
            from.2.checked_add(1)?,
        );
        (self.stair_tag(high) == LANDING).then_some(high)
    }
    // IsoGridSquare.getApparentZ: the two renderer configurations differ
    // by a 0.1 offset at the two intermediate boundaries.
    fn tread_z(&self, tile: Tile, dx: f32, dy: f32, offset: f32) -> Option<f32> {
        let (up, i) = tread(self.stair_tag(tile))?;
        let local = if up == Direction::North { dy } else { dx };
        let bounds = [0.01, 0.3333 + offset, 0.6666 + offset, 1.0];
        Some(
            tile.2 as f32
                + (bounds[i] + (bounds[i + 1] - bounds[i]) * (1.0 - local.clamp(0.0, 1.0))),
        )
    }
    pub fn on_stairs(&self, tile: Tile) -> bool {
        tread(self.stair_tag(tile)).is_some()
    }
    pub fn standing_z(&self, tile: Tile) -> f32 {
        self.tread_z(tile, 0.5, 0.5, 0.0).unwrap_or(tile.2 as f32)
    }
    pub fn matches_height(&self, tile: Tile, [x, y, z]: [f32; 3]) -> bool {
        let (dx, dy) = (x - tile.0 as f32, y - tile.1 as f32);
        let Some(low) = self.tread_z(tile, dx, dy, 0.0) else {
            return f64::from(z) == f64::from(tile.2);
        };
        let high = self.tread_z(tile, dx, dy, 0.1).unwrap();
        // Allow small network/animation interpolation differences only
        // within a verified tread. A different floor still needs a link.
        (low - 0.04..=high + 0.04).contains(&z) && z >= tile.2 as f32 && z <= tile.2 as f32 + 1.0
    }
    pub(super) fn stock_target(&self, from: Tile, dir: Direction) -> Option<Tile> {
        if let Some(to) = self.stair_transition(from, dir) {
            return (!self.obstructed(from, to) && self.gate_on(from, dir).is_none()).then_some(to);
        }
        self.cardinal_target(from, dir).ok()
    }
}
