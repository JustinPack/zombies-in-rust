//! Spatial part of vehicle authority. Rasterize the body and the projected
//! shadow separately when a pose changes, never during the movement loop.
use super::{HashMap, Tile, World};
use std::collections::BTreeSet;

type Point = (f32, f32);
type Quad = [Point; 4];

// Both polygons contribute separating axes. The stock predicate projects
// in float precision and counts exact edge contact as intersection.
fn intersects(a: &Quad, b: &Quad) -> bool {
    for poly in [a, b] {
        for i in 0..4 {
            let (x, y) = poly[i];
            let (u, v) = poly[(i + 1) % 4];
            let project = |points: &Quad| {
                points
                    .iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(px, py)| {
                        let n = (v - y) * px + (x - u) * py;
                        (lo.min(n), hi.max(n))
                    })
            };
            let (al, ah) = project(a);
            let (bl, bh) = project(b);
            if ah < bl || bh < al {
                return false;
            }
        }
    }
    true
}
fn raster(center: Point, z: i32, angle: u16, size: Point) -> Vec<Tile> {
    let (s, c) = match angle {
        0 => (0., 1.),
        90 => (1., 0.),
        180 => (0., -1.),
        270 => (-1., 0.),
        _ => f32::from(angle).to_radians().sin_cos(),
    };
    let (w, h) = (size.0 * 0.5, size.1 * 0.5);
    let body = [(-w, -h), (w, -h), (w, h), (-w, h)]
        .map(|(x, y)| (center.0 + (x * c - y * s), center.1 + (x * s + y * c)));
    let range = |p: [f32; 4]| {
        let lo = p.into_iter().fold(f32::INFINITY, f32::min);
        let hi = p.into_iter().fold(f32::NEG_INFINITY, f32::max);
        lo.ceil() as i32 - 1..=hi.floor() as i32
    };
    let mut tiles = vec![];
    for x in range(body.map(|p| p.0)) {
        for y in range(body.map(|p| p.1)) {
            let (a, b) = (x as f32, y as f32);
            if intersects(&[(a, b), (a + 1., b), (a + 1., b + 1.), (a, b + 1.)], &body) {
                tiles.push((x, y, z));
            }
        }
    }
    tiles
}
#[derive(Default)]
pub struct VehicleShape {
    pub body: Vec<Tile>,
    shadow: Vec<Tile>,
}
impl VehicleShape {
    pub fn at(
        center: Point,
        z: i32,
        angle: u16,
        body: Point,
        shadow: Point,
    ) -> Option<Self> {
        if !(-32..=31).contains(&z)
            || angle >= 360
            || ![center.0, center.1]
                .iter()
                .all(|v| (0.0..32768.0).contains(v))
            || ![body.0, body.1, shadow.0, shadow.1]
                .iter()
                .all(|v| (0.25..=12.).contains(v))
        {
            return None;
        }
        Some(Self {
            body: raster(center, z, angle, body),
            shadow: raster(center, z, angle, shadow),
        })
    }
}
type Index = HashMap<Tile, BTreeSet<i32>>;
#[derive(Default)]
pub(super) struct Vehicles {
    shapes: HashMap<i32, VehicleShape>,
    pub(super) bodies: Index,
    shadows: Index,
}
impl World {
    pub fn set_vehicle(&mut self, id: i32, shape: VehicleShape) {
        let v = &mut self.terrain.vehicles;
        if let Some(old) = v.shapes.remove(&id) {
            for (tiles, index) in [(old.body, &mut v.bodies), (old.shadow, &mut v.shadows)] {
                for tile in tiles {
                    let owners = index.get_mut(&tile).unwrap();
                    owners.remove(&id);
                    if owners.is_empty() {
                        index.remove(&tile);
                    }
                }
            }
        }
        if !shape.body.is_empty() {
            for (tiles, index) in [
                (&shape.body, &mut v.bodies),
                (&shape.shadow, &mut v.shadows),
            ] {
                for &tile in tiles {
                    index.entry(tile).or_default().insert(id);
                }
            }
            v.shapes.insert(id, shape);
        }
    }
    pub fn shadow_at(&self, tile: Tile) -> bool {
        self.terrain.vehicles.shadows.contains_key(&tile)
    }
    // Two different vehicles on opposite sides do not straddle the panel.
    pub fn vehicle_across(&self, a: Tile, b: Tile) -> bool {
        let index = &self.terrain.vehicles.bodies;
        matches!((index.get(&a),index.get(&b)),(Some(a),Some(b)) if !a.is_disjoint(b))
    }
}
