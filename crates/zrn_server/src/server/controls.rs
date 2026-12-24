//! Trusted local console only. No client packet can issue grants or edit a
//! barrier. Serialized with live simulation and checked against the catalog.
use super::*;
use crate::world::VehicleShape;
type Tile = (i32, i32, i32);

// Authority uses exact sixteenths for position and dimensions. The second
// row holds two independent sizes; a single CAS changes both or neither.
const POSE: i64 = 1 << 53;
fn vehicle_words(args: &[&str]) -> Option<(i64, i64)> {
    let [_, x, y, z, w, h, angle, sw, sh] = args else {
        return None;
    };
    let scaled = |s: &str, min: f64, max: f64| {
        let n = s.parse::<f64>().ok()? * 16.;
        ((min..=max).contains(&n) && n.fract() == 0.).then_some(n as i64)
    };
    let x = scaled(x, 0., 524287.)?;
    let y = scaled(y, 0., 524287.)?;
    let z = z.parse::<i64>().ok()?;
    let angle = angle.parse::<i64>().ok()?;
    if !(-32..=31).contains(&z) || !(0..360).contains(&angle) {
        return None;
    }
    let mut sizes = 0;
    for (i, s) in [w, h, sw, sh].into_iter().enumerate() {
        sizes |= scaled(s, 4., 192.)? << (8 * i);
    }
    Some((
        POSE | x | (y << 19) | ((z + 32) << 38) | (angle << 44),
        sizes,
    ))
}
fn vehicle(world: &crate::world::World, pose: i64, sizes: i64) -> Option<VehicleShape> {
    if !(POSE..POSE * 2).contains(&pose) {
        return None;
    }
    let [w, h, sw, sh] = u32::try_from(sizes)
        .ok()?
        .to_le_bytes()
        .map(|n| f32::from(n) / 16.);
    let center = (
        (pose & 524287) as f32 / 16.,
        ((pose >> 19) & 524287) as f32 / 16.,
    );
    let z = ((pose >> 38) & 63) as i32 - 32;
    let shape = VehicleShape::at(center, z, ((pose >> 44) & 511) as u16, (w, h), (sw, sh))?;
    shape
        .body
        .iter()
        .all(|&(x, y, z)| world.tile_exists(x, y, z))
        .then_some(shape)
}
fn footprint(world: &crate::world::World, value: i64) -> Option<Vec<Tile>> {
    if value == 0 {
        return Some(Vec::new());
    }
    if value < 0 || value >> 40 != 0 {
        return None;
    }
    let (x, y, w, h) = (
        (value & 65535) as i32,
        ((value >> 16) & 65535) as i32,
        ((value >> 32) & 15) as i32,
        ((value >> 36) & 15) as i32,
    );
    if !(1..=8).contains(&w) || !(1..=8).contains(&h) {
        return None;
    }
    let tiles: Vec<_> = (x..x + w)
        .flat_map(|a| (y..y + h).map(move |b| (a, b, 0)))
        .collect();
    tiles
        .iter()
        .all(|&(x, y, z)| world.tile_exists(x, y, z))
        .then_some(tiles)
}
impl WorldHost<'_> {
    pub(crate) fn account_id(&self, name: &str) -> Option<i32> {
        self.records
            .iter()
            .find(|(_, r)| r.account.enabled && r.account.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| id.0 as i32)
    }
    pub(super) fn serial(&self, code: i32, owner: i32) -> i64 {
        self.controls
            .get(Control(7, code, owner))
            .filter(|n| *n != 0)
            .unwrap_or(owner.into())
    }
    pub(super) fn transfer_issued(
        &mut self,
        transfers: &[(inventory::Issued, i32, i32)],
    ) -> io::Result<bool> {
        let mut changes = Vec::new();
        // Process grants as one final image. Two players may each offer a
        // different physical key to the same building. The old serials must
        // be read before either new binding is applied.
        let mut grants = std::collections::BTreeMap::new();
        let mut incoming = std::collections::BTreeMap::new();
        if !curtains::transfer(&self.controls, transfers, &mut changes)
            || !lamps::transfer(&self.controls, transfers, &mut changes)
            || !inventory::materials::transfer(&self.controls, transfers, &mut changes)
        {
            return Ok(false);
        }
        for &(token, owner, dest) in transfers {
            let inventory::Issued::Key(code) = token else {
                continue;
            };
            if owner == dest
                || !self.doors.has_code(code)
                || self.controls.get(Control(2, code, owner)) != Some(1)
                || grants.insert((code, owner), 0).is_some()
                || incoming
                    .insert((code, dest), self.serial(code, owner))
                    .is_some()
            {
                return Ok(false);
            }
        }
        for (key @ (code, dest), serial) in incoming {
            if self.controls.get(Control(2, code, dest)) == Some(1) && !grants.contains_key(&key) {
                return Ok(false);
            }
            grants.insert(key, serial);
        }
        for ((code, owner), serial) in grants {
            changes.extend([
                (Control(2, code, owner), i64::from(serial != 0)),
                (Control(7, code, owner), serial),
            ]);
        }
        if changes.is_empty() {
            return Ok(false);
        }
        self.controls.try_set_many(self.app.store(), &changes)
    }
    fn key_change(
        &mut self,
        code: i32,
        owner: i32,
        grant: bool,
        to: Option<i32>,
    ) -> io::Result<bool> {
        let key = Control(2, code, owner);
        let tag = Control(7, code, owner);
        let has = self.controls.get(key) == Some(1);
        if let Some(dest) = to {
            if !self.room_for_key(OwnerId(dest as u64), code, self.serial(code, owner) as i32) {
                return Ok(false);
            }
            return self.transfer_issued(&[(inventory::Issued::Key(code), owner, dest)]);
        } else if grant != has {
            let mut changes = vec![(key, i64::from(grant))];
            let taken = |serial: i64| {
                self.controls
                    .get(Control(15, code, serial as i32))
                    .unwrap_or_default()
                    != 0
                    || self.controls.entries().any(|(Control(k, c, o), v)| {
                        k == 2 && c == code && v == 1 && self.serial(code, o) == serial
                    })
            };
            let mut serial = owner;
            if grant && taken(owner.into()) {
                let Some(id) = (1..=64).find(|&n| !taken(n)) else {
                    return Ok(false);
                };
                serial = id as i32;
                changes.push((tag, id));
            } else if self.controls.get(tag).is_some() {
                changes.push((tag, 0));
            }
            if grant && !self.room_for_key(OwnerId(owner as u64), code, serial) {
                return Ok(false);
            }
            return self.controls.try_set_many(self.app.store(), &changes);
        }
        Ok(true)
    }
    pub(super) fn restore_controls(&mut self) -> io::Result<()> {
        self.restore_dressings()?;
        let mut serials = std::collections::HashSet::new();
        for (Control(kind, key, owner), value) in self.controls.entries() {
            match (kind, owner, value) {
                (1, 0, 0 | 1 | 3) if self.doors.has_group(key) => (),
                (2, 1.., 0 | 1)
                    if self.doors.has_code(key)
                        && self.records.contains_key(&OwnerId(owner as u64))
                        && (value == 0 || serials.insert((key, self.serial(key, owner)))) => {}
                (7, 1..=64, 0..=64)
                    if self
                        .controls
                        .get(Control(2, key, owner))
                        .is_some_and(|v| value == 0 || v == 1) => {}
                (6, 1, _)
                    if (1..=1024).contains(&key)
                        && self
                            .controls
                            .get(Control(6, key, 0))
                            .is_some_and(|pose| (pose >= POSE) == (value != 0)) => {}
                (6, 0, _)
                    if (1..=1024).contains(&key)
                        && let Some(dims) = self.controls.get(Control(6, key, 1))
                        && let Some(shape) = vehicle(self.app.world(), value, dims)
                        && !self.occupied_by_player(&shape.body) =>
                {
                    self.app.set_vehicle(key, shape)
                }
                (5 | 6, 0, _)
                    if (1..=1024).contains(&key)
                        && let Some(tiles) = footprint(self.app.world(), value)
                        && !self.occupied_by_player(&tiles) =>
                {
                    self.app.set_footprint((kind, key), tiles)
                }
                (3, 0, 0 | 1) if let Some((a, b)) = self.doors.edge(key) => {
                    self.app.obstruct_opening(
                        a,
                        b,
                        value == 1 || self.doors.plank_health(key).unwrap_or(0) != 0,
                    )
                }
                (10, 0 | 1, _)
                    if self.doors.bound_face(key, owner)
                        && let Some((a, b)) = self.doors.edge(key) =>
                {
                    self.app.obstruct_opening(
                        a,
                        b,
                        self.doors.plank_health(key).unwrap_or(0) != 0
                            || self.controls.get(Control(3, key, 0)) == Some(1),
                    )
                }
                (4, 0, _) if self.power.has(key) => (),
                (14, 0, _)
                    if self.power.has(key) && self.controls.get(Control(4, key, 0)).is_some() => {}
                // Storage import has already bound each negative Sheet location,
                // looted marker and stored key to an authenticated container.
                (12, 0, ..=-1) | (16, _, 0 | 1) => (),
                (15, 1..=64, 0..)
                    if self.doors.has_code(key)
                        && (value == 0 || serials.insert((key, i64::from(owner)))) => {}
                // Appliance import checks full site keys and validates the payload by class.
                (13, _, _) => (),
                (8, _, 0 | 1) if self.doors.has_swing(key, owner) => (),
                (9, 0, _) if self.lamps.has(key) => (),
                (17 | 19 | 21, _, _) | (22, 0, 0..) => (),
                (18, 0 | 1, _)
                    if value == 0
                        || value >> 24 == 65
                        || self.records.contains_key(&OwnerId((value >> 24) as u64)) => {}
                (20, 0 | 1, 0..) => (),
                // Storage already verified each origin, material, holder and hand.
                (23, _, ..=0) => (),
                (23, _, 1..=64) if self.records.contains_key(&OwnerId(value as u64)) => (),
                (24, 0 | 1, _) if self.records.contains_key(&OwnerId(key as u64)) => (),
                (56, index, 0..)
                    if (0..inventory::WORN_SLOTS).contains(&index)
                        && self.inventory.is_none()
                        && self.records.contains_key(&OwnerId(key as u64)) =>
                {
                    ()
                }
                // Factory restoration has bound the immutable origin to a
                // supported script, physical ID and exactly one location.
                (25, _, _) | (26, 0, 1 | 2) | (27, 0..=38, _) => (),
                // Bound to a food origin, portion image and location by Storage.
                (28, 0..=5, _) | (29, 0, _) => (),
                (30, 0..=6080, _) => (),   // approved pages or map symbols
                (52, 0, 0..=999999) => (), // immutable lock-on-write marker
                (70, 0, 0..) => (),        // validated player alarm settings and ring start
                (71, 0, 1..) => (),        // immutable original clock draw
                (72, 0, 1..) => (),        // child rolled into an existing human inventory bag
                (73, 0..=3, 0..) => (),    // floor occurrence, offsets and rotations
                (35, 0, -1..) => (),       // physical literature progress validated by Storage
                (31, _, 0..) => (), // exploration receipts validated against structural storage
                (38, _, 1..) => (), // deposits before the first withdrawal from a rolled site
                (39, _, 0..) | (40, _, 0..) | (41, 0, _) => (), // refill progress, draws, zones
                (32, 0, 1..) | (33, 0, 0..) => (), // loot parentage and drainable state
                (34, 0, 1..) => (), // consumed drainable to replacement ID
                (42, 0, 1..=38) => (), // factory-validated regional or fixed newspaper
                (43 | 44, 0, 0..) => (), // floor insertion order, offsets and drop time
                (45..=47, 0, 1..) => (), // immutable handcraft inputs, outputs and recipe
                (48, 0, 1..) | (49, 0..=16, 0..) | (50, 0, _) => (), // checked dressing history
                (51, 1.., 1..=64) => (), // zero-wear tools retained by a craft
                (127, 1.., 1..) if self.inventory.is_none() && key > 0 => (), // measured ingredient and C28 revision
                (127, 0, 0..) if self.inventory.is_none() && key > 0 => (), // source age at a measured serving
                (128, 1.., 1..) if self.inventory.is_none() && key > 0 => (), // one-shot opening, tool and allocation boundary
                (129 | 130, 1.., 1..) if self.inventory.is_none() && key > 0 => (), // powder draw and fluid chronology
                (131, 1.., 1..) if self.inventory.is_none() && key > 0 => (), // consumed spool use tied to a sewn bag
                (53, 0, 0 | 1 | 5..=10 | 14 | 15 | 19..=21) => (), // initial fluid or empty
                (53, 0, 127) if self.inventory.is_none() => (), // one script-selected named fluid
                (53, 0, 128..=140) if self.inventory.is_none() => (), // per-script hair dye choice
                (53, 0, 2 | 3 | 11 | 22 | 160..=191) if self.inventory.is_none() => (), // supplies or pigment
                (53, 0, 1_099_511_627_776..=2_199_023_255_551)
                    if self.inventory.is_none() => (), // range and species validated by restore_created
                (54, 0, 0..=50000) | (55, 0, 1..) => (), // water volume and cumulative consumption in mL
                (54, 1..=255, 131072..=16761680) if self.inventory.is_none() => (), // slot validated by restore_beverages
                (55, 1..=255, 1..) if self.inventory.is_none() => (), // consumed beverage mL
                (115, 0..=255, 1..) if self.inventory.is_none() => (), // discarded water and beverage mL
                (61, 0, 1..) => (), // opened canned food to its one physical empty tin
                (62, 0, 0..) | (63, 0, 0..) => (), // paired food age and temperature snapshots
                (74, 0, 1..) | (75, 0, _) => (), // food replacement identity and prior holder
                (76, 0, _) | (77, 0, 0..=524287) => (), // automatic removal holder and refill generation
                (78, 1.., 1..) => (), // outer bag and static site of an automatic child expiry
                (82, 0.., 0..) => (), // ordered generator supply intervals for cold compartments
                (79, _, 0..) if self.inventory.is_none() => (), // validated excess storage mass
                (85, 0, 0..=15000) if self.inventory.is_none() => (), // carried or placed bag excess
                (86, 0, 1..) | (87, 0, 0..) if self.inventory.is_none() => (), // expired floor occurrence
                (88, 0, 1..) | (89, 0..=8191, 0..) if self.inventory.is_none() => (), // cooking progress and oven temperature
                (90, 0, 1..=3) if self.inventory.is_none() => (), // immutable cooked and burnt loot flags
                (95 | 96, 0, 1..) if self.inventory.is_none() => (), // paired wearable variant
                (98, 0..=65535, 1) if self.inventory.is_none() => (), // explicit empty fluid alias
                (100, 0, 1..=32768) if self.inventory.is_none() => (), // immutable recording index + 1
                (101, 0, 0..) if self.inventory.is_none() => (), // CD currently in a portable device
                (102 | 103, 0, 1..) if self.inventory.is_none() => (), // consumed and reissued CD links
                (104, 0, 0..) if self.inventory.is_none() => (), // battery history and installed source
                (105 | 106, 0, 1..) if self.inventory.is_none() => (), // battery insertion and ejection receipts
                (126, 1..=0x00ff_ffff, 1..) if self.inventory.is_none() && key > 0 => (), // portable receiver recipe and prior charge
                (107, 0, 0..) | (107, 1, 0 | 1) if self.inventory.is_none() => (), // headphones and microphone mute
                (107, 2..=66, _) if self.inventory.is_none() => (), // portable radio preset header and bytes
                (108 | 109, 0, 1..) if self.inventory.is_none() => (), // consumed and reissued headset links
                (113, 0 | 1, 1..) if self.inventory.is_none() => (), // colored bulb installation or release
                (114, 0.., 0..) if self.inventory.is_none() => (), // current colored bulb by lamp socket
                (118, 0, 1..=10_000_000) if self.inventory.is_none() => (), // key-family padlock serial plus one
                (119, 0, 1..) if self.inventory.is_none() => (), // issued cosmetic creation hour bits + 1
                (120, 0, 1..=141) if self.inventory.is_none() => (), // immutable palette or model index + 1
                (121, 0, 0..) if self.inventory.is_none() && value <= i64::from(f32::MAX.to_bits()) => (),
                (122 | 123, 0, 1..) if self.inventory.is_none() => (), // paired wet and dry identities
                (124, 0 | 2, ..=-1) | (124, 1, 1..) if self.inventory.is_none() => (), // ground drying and rain
                (110..=112, _, _) if self.public_map.writable() => (), // validated by shared_map::Catalog::open
                (116, _, _) if self.visits.enabled() => (), // checked per owner and cell by Visits::open
                (125, 0..=5, _) if self.inventory.is_none() && (0..=32767).contains(&key) => (), // Fleet::restore_lighting
                (97 | 99, 0..=127, 0 | 1) if self.inventory.is_none() && (0..=32767).contains(&key) => (), // checked by Fleet::restore_doors
                // The curtain directory already checked sites, IDs, unique
                // physical locations and the number of recovered sheets.
                (11, _, _) | (12, 0, 0) => (),
                (12, 0, 1..=64) if self.records.contains_key(&OwnerId(value as u64)) => (),
                _ => {
                    return Err(io::Error::other(
                        "control checkpoint doesn't match account or object directory",
                    ));
                }
            }
        }
        if self.inventory.is_none() {
            for (&owner, record) in &self.records {
                if let Some(profile) = &record.profile
                    && !self.profile_fits(owner, &profile.body)
                {
                    return Err(io::Error::other("restored inventory exceeds character profile"));
                }
            }
        }
        Ok(())
    }
}
impl WorldHost<'_> {
    fn occupied_by_player(&self, tiles: &[Tile]) -> bool {
        self.records.values().any(|r| {
            let p = r
                .profile
                .as_ref()
                .map_or(PREPARED_SPAWN, |p| p.position.tile());
            tiles.contains(&p)
        }) || tiles.contains(&crate::prepared_terrain::PREPARED_SPAWN)
    }
}
impl Host<'_> {
    fn place(&mut self, kind: i32, parts: &[&str]) -> io::Result<bool> {
        let Some(id) = parts
            .first()
            .and_then(|n| n.parse::<i32>().ok())
            .filter(|i| (1..=1024).contains(i))
        else {
            return Ok(false);
        };
        let mut sizes = 0;
        let value = match parts {
            [_, "off"] => 0,
            [_, _, _, _, _, _, _, _, _] if kind == 6 => {
                let Some((pose, dims)) = vehicle_words(parts) else {
                    return Ok(false);
                };
                sizes = dims;
                pose
            }
            [_, x, y, w, h] => {
                let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                    x.parse::<u16>(),
                    y.parse::<u16>(),
                    w.parse::<u8>(),
                    h.parse::<u8>(),
                ) else {
                    return Ok(false);
                };
                if !(1..=8).contains(&w) || !(1..=8).contains(&h) {
                    return Ok(false);
                }
                i64::from(x) | (i64::from(y) << 16) | (i64::from(w) << 32) | (i64::from(h) << 36)
            }
            _ => return Ok(false),
        };
        let w = &mut self.world;
        let mut shape = VehicleShape::default();
        let fixed = if sizes != 0 {
            let Some(v) = vehicle(w.app.world(), value, sizes) else {
                return Ok(false);
            };
            shape = v;
            vec![]
        } else {
            let Some(tiles) = footprint(w.app.world(), value) else {
                return Ok(false);
            };
            tiles
        };
        let tiles = if sizes == 0 { &fixed } else { &shape.body };
        if w.occupied_by_player(tiles) {
            return Ok(false);
        }
        let key = Control(kind, id, 0);
        let dims = Control(kind, id, 1);
        let old = w.controls.get(dims).unwrap_or_default();
        if w.controls.get(key).unwrap_or_default() == value && old == sizes {
            return Ok(true);
        }
        if old != sizes {
            w.controls
                .set_many(w.app.store(), &[(key, value), (dims, sizes)])?;
        } else {
            w.controls.set(w.app.store(), key, value)?;
        }
        for peer in &mut self.live {
            if peer.climb.is_some_and(|c| c.touches(tiles)) {
                peer.climb = None;
            }
        }
        if kind == 6 {
            w.app.set_vehicle(id, shape);
        }
        w.app.set_footprint((kind, id), fixed);
        Ok(true)
    }
    fn console_speed(&mut self,value:&str)->bool {
        if !value.bytes().all(|b|b.is_ascii_digit()) {return false}
        // Bound accelerated world updates by the supported fast-forward
        // range. Zero stops the calendar without suspending the transport.
        let Ok(rate @ 0..=100)=value.parse::<u8>() else {return false};
        if self.live.iter().any(|p|p.id.is_some() && (p.overflow || p.out.len()>=MAX_NOTIFICATIONS)) {
            return false
        }
        self.world.clock.set_speed(rate);
        let frame=self.world.clock.speed_packet();
        for p in &mut self.live {
            if p.id.is_some() && !matches!(p.phase,Phase::Closing(_)) {p.notify(frame.clone())}
        }
        true
    }
    fn console_players(&self, connections:bool) {
        let mut rows=Vec::new();
        for (index,peer) in self.live.iter().enumerate() {
            let Some(id)=peer.id else {continue};
            let Some(record)=self.world.records.get(&id.owner) else {continue};
            let user=&record.account.name;
            if connections {
                // A server slot identifies the session locally. Do not write
                // transport addresses or credentials to the console.
                eprintln!("connection={}/{} slot={} player=1/4 id={} username={:?} fullyConnected={}",
                    index+1,self.live.len(),id.slot,id.online(),user,peer.active().is_some());
            } else {
                rows.push(user);
            }
        }
        if connections {
            eprintln!("Players listed");
        } else {
            eprintln!("Players connected ({}):",rows.len());
            for user in rows {eprintln!("-{user}");}
        }
    }
    pub(super) fn command(&mut self, line: &str) -> io::Result<bool> {
        let line=line.trim();
        if let Some((name,body))=line.split_once(' ') && name.eq_ignore_ascii_case("servermsg") {
            return Ok(self.console_notice(body))
        }
        if line.len() > 128 {
            return Ok(false);
        }
        let Some(mut parts)=super::command_catalog::split(line) else {return Ok(false)};
        if let Some(name)=super::command_catalog::canonical(&parts) {parts[0]=name;}
        match parts.as_slice() {
            ["nonpvp"|"nonpvp-add"|"nonpvp-remove",..]=>return self.console_zone(&parts),
            ["userlog"|"adduserlog"|"addwarningpoint"|"removeuserlog"|"clearuserlog",..]=>return self.console_userlog(&parts),
            ["tickets"|"ticket-viewed"|"ticket-answer"|"ticket-close",..]=>return self.console_ticket(&parts),
            ["help",args @ ..]=>return Ok(super::command_catalog::help(
                args,self.world.pack.assets.settings.translations.as_deref())),
            [key,value] if key.eq_ignore_ascii_case("setTimeSpeed") || key.eq_ignore_ascii_case("sts") => {
                return Ok(self.console_speed(value))
            }
            ["startrain"|"stoprain"|"stopweather"|"startstorm",..] => {
                return self.control_weather(&parts)
            }
            [mode @ ("players" | "connections" | "list")] => {
                self.console_players(*mode!="players");
                return Ok(true)
            }
            ["addxp", account, grant, flags @ ..] => {
                let use_rates=match flags { []|["-false"]=>false, ["-true"]=>true, _=>return Ok(false) };
                let Some((skill,value))=grant.split_once('=') else {return Ok(false)};
                let (Some(owner),Ok(amount))=(self.world.account_id(account),value.trim().parse::<f32>()) else {
                    return Ok(false)
                };
                return self.console_xp(OwnerId(owner as u64),skill.trim(),amount,use_rates)
            }
            ["addtosafehouse"|"kickfromsafehouse"|"releasesafehouse",..] => return self.console_house(&parts),
            ["removemapsymbolsforuser", author] => return self.remove_map_symbols(author),
            ["spawn-counts", args @ ..] => {
                return Ok(self.world.storage.spawn_counts(&self.world, args));
            }
            ["transactions", account] => {
                let Some(owner) = self.world.account_id(account) else {
                    return Ok(false);
                };
                let Some((peer, id)) = self.live.iter().find_map(|peer| {
                    let id = peer.active()?;
                    (id.owner == OwnerId(owner as u64)).then_some((peer, id))
                }) else {
                    return Ok(false);
                };
                peer.transactions.describe_pending(id.online());
                return Ok(true);
            }
            ["setcondition", account, id, value] => {
                let (Some(owner), Ok(id), Ok(value)) = (
                    self.world.account_id(account),
                    id.parse::<i32>(),
                    value.parse::<u8>(),
                ) else {
                    return Ok(false);
                };
                return self.set_condition(OwnerId(owner as u64), id, value);
            }
            ["additem", account, name, args @ ..] => {
                let Some(owner) = self.world.account_id(account) else {
                    return Ok(false);
                };
                let (args, fraction) = match args.split_last() {
                    Some((last, rest)) if last.starts_with("uses=") => {
                        let Ok(value) = last[5..].parse::<f32>() else { return Ok(false) };
                        if !(0.0..=1.0).contains(&value) {
                            return Ok(false);
                        }
                        (rest, Some(value))
                    }
                    _ => (args, None),
                };
                let (count, condition) = match args {
                    [] => (1, None),
                    [n] => (n.parse().unwrap_or(0), None),
                    [n, c] => {
                        let Ok(c) = c.parse::<u8>() else {
                            return Ok(false);
                        };
                        (n.parse().unwrap_or(0), Some(c))
                    }
                    _ => return Ok(false),
                };
                return self.issue_items(OwnerId(owner as u64), name, count, condition, fraction);
            }
            [action @ ("barricade" | "damage-barricade"), args @ ..] => {
                return self.boards(action, args);
            }
            ["battery", x, y, z, slot, arg] => {
                let (Ok(x), Ok(y), Ok(z), Ok(slot)) =
                    (x.parse(), y.parse(), z.parse(), slot.parse())
                else {
                    return Ok(false);
                };
                return self.battery((x, y), z, slot, arg);
            }
            ["construction", args @ ..] => return self.place(5, args),
            ["vehicle", args @ ..] => return self.place(6, args),
            ["transfer-key", x, y, s, from, to] => {
                let w = &mut self.world;
                let (Ok(x), Ok(y), Ok(s), Some(from), Some(to)) = (
                    x.parse(),
                    y.parse(),
                    s.parse(),
                    w.account_id(from),
                    w.account_id(to),
                ) else {
                    return Ok(false);
                };
                let Some(code) = w.doors.site(x, y, s).and_then(|k| w.doors.code(k)) else {
                    return Ok(false);
                };
                let ok = w.key_change(code, from, false, Some(to))?;
                if ok {
                    self.sync_key_changes();
                }
                return Ok(ok);
            }
            _ => (),
        }
        let [action, x, y, slot, arg] = parts.as_slice() else {
            return Ok(false);
        };
        let (Ok(x), Ok(y), Ok(slot)) = (x.parse(), y.parse(), slot.parse()) else {
            return Ok(false);
        };
        if *action == "battery" {
            return self.battery((x, y), 0, slot, arg);
        }
        if *action == "fuel" {
            let Ok(value) = arg.parse() else {
                return Ok(false);
            };
            return self.fuel((x, y), slot, value);
        }
        let w = &mut self.world;
        let Some(site) = w.doors.site(x, y, slot) else {
            return Ok(false);
        };
        match *action {
            "barrier" if matches!(*arg, "on" | "off") => {
                let Some((a, b)) = w.doors.edge(site) else {
                    return Ok(false);
                };
                let blocked = *arg == "on";
                if (w.controls.get(Control(3, site, 0)) == Some(1)) != blocked {
                    w.controls
                        .set(w.app.store(), Control(3, site, 0), i64::from(blocked))?;
                    w.app.obstruct_opening(
                        a,
                        b,
                        blocked || w.doors.plank_health(site).unwrap_or(0) != 0,
                    );
                    for p in &mut self.live {
                        if p.climb.is_some_and(|c| c.uses(site)) {
                            p.climb = None;
                        }
                    }
                }
            }
            "grant-key" | "revoke-key" => {
                let Some(code) = w.doors.code(site) else {
                    return Ok(false);
                };
                let Some(owner) = w.account_id(arg) else {
                    return Ok(false);
                };
                let ok = w.key_change(code, owner, *action == "grant-key", None)?;
                if ok {
                    self.sync_key_changes();
                }
                return Ok(ok);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
