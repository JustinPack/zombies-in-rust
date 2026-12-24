//! Vertical LOTP topology. Only a complete B/M/T sequence, bracketed by
//! clear floor squares in the same authenticated set, can change a floor.
use super::*;
use Direction::{East, North, South, West};

type Tile = (i32, i32, i32);
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Level {
    pub walk: u64,
    pub walls: [u64; 2],
    pub fences: [u64; 2],
    pub climbing: Climbing,
    pub steps: [u64; 6], // north B/M/T, west B/M/T
}
// A BTreeMap node reserves room for eleven complete levels, even for a
// roof with only one nonzero mask. Recipes retain just the nonzero words;
// the full Level exists on the stack only while compiling a neighborhood.
#[derive(Default, PartialEq, Eq)]
pub(super) struct Packed(Box<[u64]>);
impl Packed {
    pub(super) fn compile(floors: BTreeMap<i32, Level>) -> Self {
        let mut words = Vec::new();
        for (z, l) in floors {
            let tag = words.len();
            words.push((z + 32) as u64);
            for (i, mask) in [l.walk]
                .into_iter()
                .chain(l.walls)
                .chain(l.fences)
                .chain(l.steps)
                .chain([l.climbing.exterior])
                .chain(l.climbing.tall)
                .enumerate()
            {
                if mask != 0 {
                    words[tag] |= 1 << (6 + i);
                    words.push(mask);
                }
            }
        }
        Self(words.into_boxed_slice())
    }
    fn entries(&self) -> impl Iterator<Item = (i32, Level)> + '_ {
        let mut input = self.0.iter().copied();
        std::iter::from_fn(move || {
            let tag = input.next()?;
            let mut present = tag >> 6;
            let mut next = || {
                let take = present & 1 != 0;
                present >>= 1;
                if take {
                    input.next().expect("compiled level word")
                } else {
                    0
                }
            };
            let level = Level {
                walk: next(),
                walls: std::array::from_fn(|_| next()),
                fences: std::array::from_fn(|_| next()),
                steps: std::array::from_fn(|_| next()),
                climbing: Climbing {
                    exterior: next(),
                    tall: [next(), next()],
                },
            };
            Some(((tag & 63) as i32 - 32, level))
        })
    }
}
impl Level {
    fn wall(self, bit: u64, dir: Direction) -> bool {
        match dir {
            North => self.walls[0] & bit != 0,
            West => self.walls[1] & bit != 0,
            _ => false,
        }
    }
}
type Pages = BTreeMap<Coord, Arc<Recipe>>;
fn square(pages: &Pages, (x, y, z): Tile) -> Option<(Level, u64)> {
    let page = pages.get(&(x.div_euclid(8), y.div_euclid(8)))?;
    let bit = 1u64 << (x.rem_euclid(8) + 8 * y.rem_euclid(8));
    let level = match page.levels.entries().find(|(floor, _)| *floor == z) {
        Some((_, l)) => l,
        None if z == 0 => Level {
            walk: page.walk,
            walls: page.walls,
            ..Level::default()
        },
        _ => return None,
    };
    Some((level, bit))
}
fn adjacent((x, y, z): Tile, dir: Direction) -> Tile {
    let (dx, dy) = dir.delta();
    (x + dx, y + dy, z)
}
fn flight(pages: &Pages, world: &mut World, bottom: Tile, axis: usize) -> bool {
    let up = [North, West][axis];
    let lower = adjacent(bottom, up.opposite());
    let Some((base, bit)) = square(pages, lower) else {
        return false;
    };
    if base.walk & bit == 0 || base.wall(bit, up) {
        return false;
    }
    let mut t = bottom;
    for i in 0..3 {
        let Some((level, bit)) = square(pages, t) else {
            return false;
        };
        if level.steps[3 * axis + i] & bit == 0 || (i < 2 && level.wall(bit, up)) {
            return false;
        }
        // No upper floor covering the stairwell, nor a wall across its
        // upper exit. A wall *behind* the lower top tread is not the exit.
        if let Some((above, b)) = square(pages, (t.0, t.1, t.2 + 1))
            && (above.walk & b != 0
                || above.steps.iter().any(|m| m & b != 0)
                || (i == 2 && above.wall(b, up)))
        {
            return false;
        }
        t = adjacent(t, up);
    }
    t.2 += 1;
    if !square(pages, t).is_some_and(|(level, bit)| level.walk & bit != 0) {
        return false;
    }
    world.install_stairs(bottom, up)
}
fn bits(mut mask: u64) -> impl Iterator<Item = i32> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let i = mask.trailing_zeros();
        mask &= mask - 1;
        Some(i as i32)
    })
}
pub(super) fn attach(pages: &Pages, world: &mut World, map: &mut Map) -> io::Result<()> {
    // Bound additional non-ground terrain independently of LOTP file size.
    let mut budget = 512 * 1024usize;
    let mut flights = Vec::new();
    for (&(wx, wy), page) in pages {
        for (z, level) in page.levels.entries() {
            let tile = |sq: i32| (wx * 8 + sq % 8, wy * 8 + sq / 8, z);
            for axis in 0..2 {
                if map.audit() != super::super::Audit::None {
                    for sq in bits(level.climbing.tall[axis] & level.climbing.exterior) {
                        let other = adjacent(tile(sq), [North, West][axis]);
                        if square(pages, other).is_some_and(|(l, b)| l.climbing.exterior & b != 0) {
                            map.2.tall.entry((wx, wy, z)).or_default()[axis] |= 1u64 << sq;
                        }
                    }
                    for sq in bits(level.fences[axis] & level.walk) {
                        let other = adjacent(tile(sq), [North, West][axis]);
                        if square(pages, other).is_some_and(|(l, b)| l.walk & b != 0) {
                            map.2.fences.entry((wx, wy, z)).or_default()[axis] |= 1u64 << sq;
                        }
                    }
                }
                for sq in bits(level.steps[axis * 3]) {
                    if flights.len() >= 16384 {
                        return Err(bad());
                    }
                    flights.push((tile(sq), axis));
                }
            }
            if z == 0 {
                continue;
            }
            budget = budget
                .checked_sub(level.walk.count_ones() as usize)
                .ok_or_else(bad)?;
            let mut mask = [0u8; 64];
            for sq in bits(level.walk) {
                let from = tile(sq);
                for dir in [North, East, South, West] {
                    if level.wall(1 << sq, dir) {
                        continue;
                    }
                    if let Some((other, bit)) = square(pages, adjacent(from, dir))
                        && other.walk & bit != 0
                        && !other.wall(bit, dir.opposite())
                    {
                        mask[sq as usize] |= 1 << dir.index();
                    }
                }
            }
            if level.walk != 0 {
                world.stage_stock_chunk((wx, wy), z, level.walk, &mask);
                map.2.levels.entry(z).or_default().insert((wx, wy), mask);
            }
        }
    }
    for (bottom, axis) in flights {
        flight(pages, world, bottom, axis);
    }
    Ok(())
}
