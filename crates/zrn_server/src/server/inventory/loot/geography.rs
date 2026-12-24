//! Optional private v251 metadata from the same preparation as the room
//! headers. Bind complete source bytes but retain only the picker inputs.
use super::*;
use ring::digest::{Context, SHA256, digest};
use std::io::Read;

type Index = HashMap<(i32, i32), Vec<Arc<Zone>>>;

#[derive(Default)]
pub(super) struct Geography {
    pub(super) config: Configurator,
    world: Option<([u8; 32], i64)>,
    zone_digest: Option<[u8; 32]>,
    zones: Index,
}
struct Zone {
    labels: [Option<Label>; 2],
    ordinal: i32,
    original: Arc<str>,
    uuid: u128,
    last_action: i32,
    seen: i32,
    construction: bool,
    x: std::ops::Range<i32>,
    y: std::ops::Range<i32>,
    polygon: Vec<(f32, f32)>,
    uncertain: bool,
    kind: Arc<str>,
    name: Arc<str>,
    respawn: Option<(i32, i32, bool)>,
}

impl Picker {
    pub(in crate::server) fn has_respawn_zones(&self) -> bool {
        self.geography.zone_digest.is_some()
    }
    pub(in crate::server) fn rally_ground(&self, x: i32, y: i32) -> bool {
        let geo = &self.geography;
        if geo.zone_digest.is_none() { return false; }
        let cell = (x.div_euclid(32), y.div_euclid(32));
        for zone in geo.zones.get(&cell).into_iter().flatten() {
            if !zone.x.contains(&x) || !zone.y.contains(&y) { continue; }
            if zone.uncertain || (matches!(zone.kind.as_ref(), "Forest" | "DeepForest")
                && zone.contains(x, y)) {
                return false;
            }
        }
        true
    }
    pub(in crate::server) fn respawn_zone(
        &self,
        (x, y, _): (i32, i32, i32),
    ) -> Option<(i32, i32, bool)> {
        let zones = self
            .geography
            .zones
            .get(&(x.div_euclid(32), y.div_euclid(32)))?;
        let mut fallback = None;
        for zone in zones.iter().rev() {
            if !zone.x.contains(&x) || !zone.y.contains(&y) {
                continue;
            }
            // An unresolved thick polyline may shadow an earlier match. Treat
            // its bounding area as a veto, never as a positive zone hit.
            if !zone.uncertain && !zone.contains(x, y) {
                continue;
            }
            let value = if zone.uncertain { None } else { zone.respawn };
            if zone.preferred() {
                return value;
            }
            fallback.get_or_insert(value);
        }
        fallback.flatten()
    }
}

fn optional(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("stock-loot metadata size limit"));
    }
    Ok(Some(bytes))
}

impl Geography {
    pub(super) fn load(path: &Path, geometry: &terrain::RoomGeometry) -> io::Result<Self> {
        let mut out = Self::default();
        if let Some(bytes) = optional(&path.join("map_worldgen.bin"), 10_000)? {
            let seed = world_seed(&bytes)
                .ok_or_else(|| io::Error::other("invalid v251 stock-loot worldgen metadata"))?;
            out.world = Some((digest(&SHA256, &bytes).as_ref().try_into().unwrap(), seed));
        }
        if let Some(bytes) = optional(&path.join("map_zone.bin"), 64 << 20)? {
            read_zones(&bytes, &mut out.zones, geometry, &mut out.config)
                .ok_or_else(|| io::Error::other("invalid v251 stock-loot zone metadata"))?;
            out.zone_digest = Some(digest(&SHA256, &bytes).as_ref().try_into().unwrap());
        }
        Ok(out)
    }
    pub(super) fn bind(&self, h: &mut Context) {
        if let Some((sha, _)) = &self.world {
            h.update(b"stock-loot-worldgen-v1");
            h.update(sha);
        }
        if let Some(sha) = &self.zone_digest {
            h.update(b"stock-loot-zone-v1");
            h.update(sha);
        }
    }
    pub(super) fn in_zone(&self, (x, y, _): (i32, i32, i32), names: &[Label]) -> bool {
        // Procedural forceForZones uses the ground-storey zones at this x/y.
        let cell = (x.div_euclid(32), y.div_euclid(32));
        self.zones.get(&cell).is_some_and(|zones| {
            zones.iter().any(|zone| {
                zone.labels
                    .iter()
                    .flatten()
                    .any(|id| names.binary_search(id).is_ok())
                    && zone.contains(x, y)
            })
        })
    }
    pub(super) fn has_zone(&self, x: i32, y: i32, name: &str) -> bool {
        let cell = (x.div_euclid(32), y.div_euclid(32));
        self.zones.get(&cell).is_some_and(|zones| zones.iter().any(|zone| {
            (zone.kind.as_ref() == name || zone.name.as_ref() == name)
                && zone.contains(x, y)
        }))
    }
    /// Exact ground-storey picker hits in source order. An unsupported
    /// outline may mask a hit, so absence is only meaningful for a
    /// covered point without a pending outline.
    pub(super) fn script_zones(
        &self, lua: &mlua::Lua, x: i32, y: i32, full: bool,
    ) -> mlua::Result<mlua::Table> {
        let rows=lua.create_table()?;
        let mut complete=self.zone_digest.is_some();
        let key=(x.div_euclid(32),y.div_euclid(32));
        for zone in self.zones.get(&key).into_iter().flatten() {
            if !zone.x.contains(&x) || !zone.y.contains(&y) { continue; }
            if zone.uncertain {
                complete=false;
                continue;
            }
            if !zone.contains(x,y) { continue; }
            let row=lua.create_table()?;
            row.raw_set("kind",zone.kind.as_ref())?;
            row.raw_set("name",zone.name.as_ref())?;
            if full {
                let id=zone.uuid;
                row.raw_set("ordinal",zone.ordinal)?;
                row.raw_set("uuid",format!(
                    "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
                    id>>96,(id>>80) as u16,(id>>64) as u16,(id>>48) as u16,id&0xffff_ffff_ffff
                ))?;
                row.raw_set("originalName",zone.original.as_ref())?;
                row.raw_set("x",zone.x.start)?;
                row.raw_set("y",zone.y.start)?;
                row.raw_set("w",zone.x.end-zone.x.start)?;
                row.raw_set("h",zone.y.end-zone.y.start)?;
                row.raw_set("seen",zone.seen)?;
                row.raw_set("lastAction",zone.last_action)?;
                row.raw_set("construction",zone.construction)?;
                if !zone.polygon.is_empty() {
                    let points=zone.polygon.iter().flat_map(|&(px,py)| [px as i32,py as i32]);
                    row.raw_set("points",lua.create_sequence_from(points)?)?;
                }
            }
            rows.raw_push(row)?;
        }
        rows.raw_set("complete",complete)?;
        Ok(rows)
    }
    pub(super) fn building_names(&self, x: i32, y: i32) -> Vec<&str> {
        let cell = (x.div_euclid(32), y.div_euclid(32));
        let mut names = Vec::new();
        for zone in self.zones.get(&cell).into_iter().flatten() {
            if zone.kind.as_ref() != "BuildingName" {
                continue;
            }
            if zone.uncertain && zone.x.contains(&x) && zone.y.contains(&y) {
                break;
            }
            if zone.contains(x, y) {
                names.push(zone.name.as_ref());
            }
        }
        names
    }
    pub(super) fn region(&self, (x, y, _): (i32, i32, i32)) -> Option<&str> {
        self.first_zone(x, y, "Region")
    }
    pub(super) fn first_zone(&self, x: i32, y: i32, kind: &str) -> Option<&str> {
        self.zone_digest?;
        let cell = (x.div_euclid(32), y.div_euclid(32));
        for zone in self.zones.get(&cell).into_iter().flatten() {
            if zone.kind.as_ref() != kind {
                continue;
            }
            if zone.uncertain && zone.x.contains(&x) && zone.y.contains(&y) {
                return None;
            }
            if zone.contains(x, y) {
                return Some(&zone.name);
            }
        }
        (kind == "Region").then_some("General")
    }
    pub(super) fn cutoff(&self, site: Site, enabled: bool) -> u8 {
        let Some((_, seed)) = self.world else {
            return site.intensity;
        };
        if enabled && site.intensity != 0 {
            let x = f64::from(site.tile.0.div_euclid(8));
            let y = f64::from(site.tile.1.div_euclid(8));
            // 42.22.2 VoronoiNoise.lua uses a single point per section and
            // two successive seeds. Either cutoff masks the raw lot byte.
            if gap(seed, x / 12., y / 12.) < 0.15 || gap(seed + 1, x / 55., y / 55.) < 0.08 {
                return 0;
            }
        }
        site.intensity
    }
}

fn world_seed(bytes: &[u8]) -> Option<i64> {
    let mut b = bytes.strip_prefix(b"WGEN")?;
    if stock::int(&mut b)? != 251 {
        return None;
    }
    let text = std::str::from_utf8(stock::text(&mut b, 32767)?).ok()?;
    let hash = text
        .encode_utf16()
        .fold(0i32, |v, n| v.wrapping_mul(31).wrapping_add(i32::from(n)));
    let min_x = stock::int(&mut b)? as i32;
    let min_y = stock::int(&mut b)? as i32;
    let max_x = stock::int(&mut b)? as i32;
    let max_y = stock::int(&mut b)? as i32;
    (min_x <= max_x && min_y <= max_y && b.is_empty()).then_some(i64::from(hash))
}

// java.util.Random's deterministic 48-bit sequence is used only to locate
// fixed points in world geometry. It never supplies random item draws.
fn gap(seed: i64, x: f64, y: f64) -> f64 {
    const MULT: u64 = 0x5deece66d;
    const MASK: u64 = (1 << 48) - 1;
    let mut closest = f64::INFINITY;
    let mut second = f64::INFINITY;
    let (cx, cy) = (x.floor() as i64, y.floor() as i64);
    for sx in cx - 1..=cx + 1 {
        for sy in cy - 1..=cy + 1 {
            let n = seed ^ (sx * 1619) ^ (sy * 31337);
            let mixed = n.wrapping_mul(n).wrapping_mul(n).wrapping_mul(60493);
            let hash = ((mixed >> 13) ^ mixed) as i32;
            let mut state = (hash as u64 ^ MULT) & MASK;
            let mut next = || {
                state = state.wrapping_mul(MULT).wrapping_add(11) & MASK;
                state
            };
            let mut unit = || {
                let high = next() >> 22;
                let low = next() >> 21;
                ((high << 27) | low) as f64 / (1u64 << 53) as f64
            };
            let dx = x - (sx as f64 + unit());
            let dy = y - (sy as f64 + unit());
            let d = dx * dx + dy * dy;
            if d < closest {
                second = closest;
                closest = d;
            } else if d < second {
                second = d;
            }
        }
    }
    second - closest
}

fn bytes<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (data, tail) = b.split_at_checked(n)?;
    *b = tail;
    Some(data)
}
fn short(b: &mut &[u8]) -> Option<usize> {
    let n = i16::from_be_bytes(bytes(b, 2)?.try_into().ok()?);
    usize::try_from(n).ok()
}

fn read_zones(
    input: &[u8],
    index: &mut Index,
    geometry: &terrain::RoomGeometry,
    config: &mut Configurator,
) -> Option<()> {
    let mut b = input.strip_prefix(b"ZONE")?;
    if stock::int(&mut b)? != 251 {
        return None;
    }
    let count = stock::int(&mut b)?;
    if count > 32767 {
        return None;
    }
    let labels = (0..count)
        .map(|_| {
            std::str::from_utf8(stock::text(&mut b, 32767)?)
                .ok()
                .map(Arc::<str>::from)
        })
        .collect::<Option<Vec<_>>>()?;
    let mut bindings = 1_048_576usize;
    let mut vertices = 2_097_152usize;
    let zone_count = i32::try_from(stock::int(&mut b)?).ok()?;
    for id in 1..=zone_count {
        let name = labels.get(short(&mut b)?)?;
        let kind = labels.get(short(&mut b)?)?;
        let x = stock::int(&mut b)? as i32;
        let y = stock::int(&mut b)? as i32;
        let z = bytes(&mut b, 1)?[0] as i8;
        let width = i32::try_from(stock::int(&mut b)?).ok()?;
        let height = i32::try_from(stock::int(&mut b)?).ok()?;
        let x2 = x.checked_add(width)?;
        let y2 = y.checked_add(height)?;
        let shape = bytes(&mut b, 1)?[0];
        let mut thick = false;
        let mut points = &[][..];
        if shape != 0 {
            if shape > 3 {
                return None;
            }
            if shape == 2 {
                thick = bytes(&mut b, 1)?[0] as i8 > 0;
            }
            let n = short(&mut b)?;
            if n % 2 != 0 {
                return None;
            }
            points = bytes(&mut b, n * 4)?;
        }
        let seen = stock::int(&mut b)? as i32;
        let construction = bytes(&mut b, 1)?[0];
        if construction > 1 {
            return None;
        }
        let last_action=stock::int(&mut b)? as i32;
        let original=labels.get(short(&mut b)?)?;
        let uuid=u128::from_be_bytes(bytes(&mut b,16)?.try_into().ok()?);
        // Point markers and zero-width polylines contain no squares.
        if z != 0
            || kind.eq_ignore_ascii_case("WorldGen")
            || shape == 1
            || shape == 2 && !thick
            || !(1..=1202).contains(&width)
            || !(1..=1202).contains(&height)
        {
            continue;
        }
        let covered = (x.div_euclid(256)..=(x2 - 1).div_euclid(256)).any(|cx| {
            (y.div_euclid(256)..=(y2 - 1).div_euclid(256))
                .any(|cy| geometry.loot_intensity((cx * 32, cy * 32)).is_some())
        });
        if !covered {
            continue;
        }
        if shape == 3 && points.len() < 24 {
            return None;
        }
        vertices = vertices.checked_sub(points.len() / 8)?;
        let mut polygon = Vec::with_capacity(points.len() / 8);
        while !points.is_empty() {
            polygon.push((
                stock::int(&mut points)? as i32 as f32,
                stock::int(&mut points)? as i32 as f32,
            ));
        }
        let zone =
            Arc::new(Zone {
                labels: [config.register_zone(kind), config.register_zone(name)],
                ordinal: id,
                original: Arc::clone(original),
                uuid,
                last_action,
                seen,
                construction: construction!=0,
                x: x..x2,
                y: y..y2,
                polygon,
                name: Arc::clone(name),
                kind: Arc::clone(kind),
                uncertain: thick,
                respawn: matches!(kind.as_ref(), "TownZone" | "TownZones" | "TrailerPark")
                    .then_some((id, seen, construction != 0)),
            });
        for cx in x.div_euclid(32)..=(x2 - 1).div_euclid(32) {
            for cy in y.div_euclid(32)..=(y2 - 1).div_euclid(32) {
                if geometry.loot_intensity((cx * 4, cy * 4)).is_none() {
                    continue;
                }
                bindings = bindings.checked_sub(1)?;
                let list = index.entry((cx, cy)).or_default();
                if list.len() == 4096 {
                    return None;
                }
                list.push(Arc::clone(&zone));
            }
        }
    }
    // Consume the spawned-zombie table without importing actor identities.
    for _ in 0..stock::int(&mut b)? {
        std::str::from_utf8(stock::text(&mut b, 32767)?).ok()?;
        let n = stock::int(&mut b)? as usize;
        bytes(&mut b, n.checked_mul(16)?)?;
    }
    b.is_empty().then_some(())
}

impl Zone {
    fn preferred(&self) -> bool {
        matches!(
            self.kind.as_ref(),
            "DeepForest"
                | "Farm"
                | "FarmLand"
                | "Forest"
                | "Vegitation"
                | "Nav"
                | "TownZone"
                | "TrailerPark"
        )
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        if self.uncertain || !self.x.contains(&x) || !self.y.contains(&y) {
            return false;
        }
        let Some(&(mut ax, mut ay)) = self.polygon.last() else {
            return true;
        };
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut winding = 0;
        for &(bx, by) in &self.polygon {
            let side = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
            if ay <= py && by > py && side > 0. {
                winding += 1;
            } else if ay > py && by <= py && side < 0. {
                winding -= 1;
            }
            (ax, ay) = (bx, by);
        }
        winding != 0
    }
}
