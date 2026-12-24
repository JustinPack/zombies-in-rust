//! Compile only the signed-off 42.22.2 source set. Verify the entire set
//! before parsing any member. This VM shares nothing with operator scripts.
use super::*;
use mlua::{ChunkMode, Function, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};
use ring::digest::{Context, SHA256};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};

const PIN: &str = "0c20b7b07508494c7da89583447e6a240490d33f07ce9dedf21ab322e8970703";
const SUBURBS: &str = "25a15471f95fb56ebe7ac405c4a85705d18b3ee12a2bd7fe379e2c71e3bc36b1";
const SOURCES: [&str; 9] = [
    "Distribution_BagsAndContainers",
    "Distribution_BinJunk",
    "Distribution_ClosetJunk",
    "Distribution_CounterJunk",
    "Distribution_DeskJunk",
    "Distribution_ShelfJunk",
    "Distribution_SideTableJunk",
    "ProceduralDistributions",
    "Distributions",
];
impl Picker {
    pub(in crate::server) fn identity(&self, prior: [u8; 32]) -> [u8; 32] {
        let mut h = Context::new(&SHA256);
        h.update(b"stock-loot-v1");
        h.update(&prior);
        h.update(PIN.as_bytes());
        if self.tiles {
            h.update(b"stock-loot-tiles-v1:4424d40dca19ca4f1993fc32e0c4746bcbf284041811b0ceb8cfea19c74f08da");
        }
        if self.no_fill.is_some() {
            h.update(b"stock-loot-suburbs-v1");
            h.update(SUBURBS.as_bytes());
        }
        self.geography.bind(&mut h);
        self.overlays.bind(&mut h);
        h.finish().as_ref().try_into().unwrap()
    }
    pub(in crate::server) fn load(
        base: &Path,
        defs: &Definitions,
        assets: &Assets,
        geometry: &terrain::RoomGeometry,
    ) -> io::Result<Option<Self>> {
        let path = base.join("stock-loot");
        if !path.try_exists()? {
            return Ok(None);
        }
        if !defs.enabled() {
            return Err(io::Error::other(
                "stock-loot requires authenticated stock-items",
            ));
        }
        let mut sources = Vec::new();
        let mut h = Context::new(&SHA256);
        let mut budget = 8 << 20;
        for file in SOURCES {
            let mut bytes = Vec::new();
            std::fs::File::open(path.join(format!("{file}.lua")))?
                .take(budget + 1)
                .read_to_end(&mut bytes)?;
            budget = budget.checked_sub(bytes.len() as u64).ok_or_else(invalid)?;
            h.update(&(bytes.len() as u32).to_be_bytes());
            h.update(&bytes);
            sources.push(bytes);
        }
        if h.finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            != PIN
        {
            return Err(io::Error::other("wrong stock-loot distribution set"));
        }
        let merge = path.join("SuburbsDistributions.lua");
        let merge = if merge.try_exists()? {
            let mut bytes = Vec::new();
            std::fs::File::open(merge)?
                .take(65536)
                .read_to_end(&mut bytes)?;
            let hash = ring::digest::digest(&SHA256, &bytes);
            if !hash
                .as_ref()
                .iter()
                .enumerate()
                .all(|(i, b)| u8::from_str_radix(&SUBURBS[i * 2..i * 2 + 2], 16) == Ok(*b))
            {
                return Err(io::Error::other("wrong stock-loot suburbs script"));
            }
            Some(bytes)
        } else {
            None
        };
        let rules = Rules::parse(assets.sandbox())
            .ok_or_else(|| io::Error::other("invalid loot settings"))?;
        let mut script_tiles = HashMap::new();
        let sprites = terrain::RoomGeometry::loot_sprites(&path, &mut script_tiles)?;
        let mut geography = geography::Geography::load(&path, geometry)?;
        geography.config.preprocess(geometry, defs);
        let mut picker = Self::compile(sources, merge, defs, rules, sprites.as_ref(), geography)
            .map_err(|e| io::Error::other(format!("stock-loot: {e}")))?;
        picker.overlays = overlays::Index::load(&path, sprites.as_ref())?;
        picker.script_tiles = script_tiles;
        Ok(Some(picker))
    }
    fn compile(
        sources: Vec<Vec<u8>>,
        merge: Option<Vec<u8>>,
        defs: &Definitions,
        rules: Rules,
        sprites: Option<&HashMap<String, u32>>,
        mut geography: geography::Geography,
    ) -> mlua::Result<Self> {
        let lua = Lua::new_with(StdLib::TABLE, LuaOptions::default())?;
        lua.set_memory_limit(64 << 20)?;
        let used = AtomicUsize::new(0);
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(10000),
            move |_, _| {
                if used.fetch_add(1, Ordering::Relaxed) >= 1000 {
                    return Err(mlua::Error::runtime("distribution instruction budget"));
                }
                Ok(VmState::Continue)
            },
        );
        let env = lua.create_table()?;
        env.raw_set("table", lua.globals().raw_get::<Table>("table")?)?;
        env.raw_set("Distributions", lua.create_table()?)?;
        for (file, bytes) in SOURCES.into_iter().zip(sources) {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            lua.load(bytes)
                .set_name(file)
                .set_mode(ChunkMode::Text)
                .set_environment(env.clone())
                .exec()?;
        }
        let no_fill = merge
            .map(|bytes| merge_suburbs(&lua, &env, &bytes))
            .transpose()?;
        let procedures = env
            .raw_get::<Table>("ProceduralDistributions")?
            .raw_get::<Table>("list")?;
        let ordered = procedures
            .pairs::<String, Table>()
            .collect::<mlua::Result<BTreeMap<_, _>>>()?;
        if ordered.is_empty() || ordered.len() > u16::MAX as usize {
            return Err(mlua::Error::runtime("procedural list size"));
        }
        let mut ids = HashMap::with_capacity(ordered.len());
        let mut lists = Vec::with_capacity(ordered.len());
        let mut listed = HashSet::new();
        for (name, t) in ordered {
            ids.insert(name, lists.len() as u16 + 1);
            lists.push(Distribution::extract(&t, defs, &rules, &mut listed)?);
        }
        let mut rooms = HashMap::new();
        let mut bags = HashMap::new();
        let mut script_bags = BTreeMap::new();
        let suburbs = env.raw_get::<Table>("SuburbsDistributions")?;
        for entry in suburbs.pairs::<Value, Value>() {
            let (Value::String(name), Value::Table(t)) = entry? else {
                continue;
            };
            if t.contains_key("rolls")? {
                let distribution = std::sync::Arc::new(Distribution::extract(
                    &t, defs, &rules, &mut listed,
                )?);
                // A named distribution is visible to scripts even
                // if no eligible physical bag can be built for it.
                script_bags.insert(name.to_str()?.to_string(), std::sync::Arc::clone(&distribution));
                if let Some((id, d)) = defs.loot_item(&name.to_str()?)
                    && d.simple
                    && d.bag.is_some()
                    && bags
                        .insert(id, distribution)
                        .is_some()
                {
                    return Err(mlua::Error::runtime("ambiguous bag distribution"));
                }
                continue;
            }
            let mut room = Room {
                shop: flag(&t, "isShop")?,
                ..Room::default()
            };
            for entry in t.pairs::<Value, Value>() {
                let (Value::String(kind), value) = entry? else { continue };
                let v = match value {
                    Value::Table(v) => v,
                    Value::Number(n) => { room.fill_rand = n as i32; continue; }
                    Value::Integer(n) => { room.fill_rand = n as i32; continue; }
                    Value::String(value) => {
                        room.info.push((kind.to_str()?.to_string(), value.to_str()?.to_string()));
                        continue;
                    }
                    _ => continue,
                };
                let source = if flag(&v, "procedural")? {
                    Source::Procedural(procedural(&v, &ids, sprites, &geography.config)?.into_boxed_slice())
                } else if v.contains_key("rolls")? && v.contains_key("items")? {
                    Source::Direct(Box::new(Distribution::extract(&v, defs, &rules, &mut listed)?))
                } else {
                    continue;
                };
                let kind = geography.config.register(&kind.to_str()?);
                if flag(&v, "isShop")? {
                    room.shops.insert(kind);
                }
                room.containers.insert(kind, source);
            }
            room.compact_room();
            rooms.insert(geography.config.register(&name.to_str()?), room);
        }
        if geography
            .config
            .lookup("all")
            .and_then(|id| rooms.get(&id))
            .is_none_or(|r| r.containers.is_empty())
        {
            return Err(mlua::Error::runtime("missing all-room fallback"));
        }
        rooms.shrink_to_fit();
        bags.shrink_to_fit();
        listed.shrink_to_fit();
        Ok(Self {
            rules,
            rooms,
            bags,
            no_fill,
            geography,
            overlays: overlays::Index::default(),
            lists,
            listed,
            script_bags,
            script_procedures: ids.into_iter().collect(),
            tiles: sprites.is_some(),
            script_tiles: HashMap::new(),
        })
    }
}
// Only the three signed distribution merge events run here. The isolated
// loader gets no operator callbacks or access to a running server's globals.
fn merge_suburbs(lua: &Lua, env: &Table, bytes: &[u8]) -> mlua::Result<HashSet<String>> {
    let events = lua.create_table()?;
    let hooks = [
        "OnPreDistributionMerge",
        "OnDistributionMerge",
        "OnPostDistributionMerge",
    ];
    let callbacks = lua.create_table()?;
    for hook in hooks {
        let slot = lua.create_table()?;
        let registered = callbacks.clone();
        slot.raw_set(
            "Add",
            lua.create_function(move |_, f: Function| {
                if registered.contains_key(hook)? {
                    return Err(mlua::Error::runtime("duplicate distribution callback"));
                }
                registered.raw_set(hook, f)
            })?,
        )?;
        events.raw_set(hook, slot)?;
    }
    env.raw_set("Events", events)?;
    lua.load(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
        .set_name("SuburbsDistributions")
        .set_mode(ChunkMode::Text)
        .set_environment(env.clone())
        .exec()?;
    if env.raw_get::<Table>("Distributions")?.raw_len() != 1 {
        return Err(mlua::Error::runtime("unexpected distribution layer"));
    }
    for hook in hooks {
        callbacks.raw_get::<Function>(hook)?.call::<()>(())?;
    }
    env.raw_get::<Table>("NoContainerFillRooms")?
        .pairs::<String, Table>()
        .map(|entry| entry.map(|(name, _)| name))
        .collect()
}
fn flag(t: &Table, key: &str) -> mlua::Result<bool> {
    Ok(matches!(t.raw_get::<Value>(key)?, Value::Boolean(true)))
}
pub(super) fn procedure_hash(name: &str) -> u32 {
    let hash = name.encode_utf16()
        .fold(0u32, |v, n| v.wrapping_mul(31).wrapping_add(u32::from(n)));
    hash ^ (hash >> 16)
}
fn procedural(
    t: &Table,
    ids: &HashMap<String, u16>,
    sprites: Option<&HashMap<String, u32>>,
    config: &Configurator,
) -> mlua::Result<Vec<Choice>> {
    let mut entries = Vec::new();
    let Some(list) = t.raw_get::<Option<Table>>("procList")? else {
        return Ok(entries);
    };
    for row in list.sequence_values::<Table>() {
        let row = row?;
        let name = row.raw_get::<String>("name")?;
        let Some(&id) = ids.get(&name) else {
            continue;
        };
        // Unresolved predicates never become unconditional choices.
        let resolve = |names: String| {
            names
                .split(';')
                .filter_map(|key| Configurator::sprite(sprites, key))
                .collect()
        };
        let predicate = |key: &str| {
            row.raw_get::<Option<String>>(key)
                .map(|names| names.filter(|s| !s.trim().is_empty()))
        };
        let mut predicates = Vec::new();
        for key in ["forceForItems", "forceForTiles", "forceForZones", "forceForRooms"] {
            if let Some(names) = predicate(key)? {
                predicates.push((key, names));
            }
        }
        let compile = |(key, names): &(&'static str, String)| match *key {
            "forceForItems" => Force::Contents(resolve(names.clone())),
            "forceForTiles" => Force::Square(resolve(names.clone())),
            "forceForZones" => Force::Zones(config.selectors(names)),
            _ => Force::Building(config.selectors(names)),
        };
        let force = predicates.first().map(&compile);
        let fallback = if matches!(&force, Some(Force::Contents(_))) {
            predicates.get(1).map(compile)
        } else {
            None
        };
        let hash = procedure_hash(&name);
        let field = |key| {
            row.raw_get::<Option<i32>>(key)
                .map(Option::unwrap_or_default)
        };
        let weight_chance = field("weightChance")?;
        entries.push(Choice {
            id,
            name: name.into_boxed_str(),
            predicates: predicates.into_boxed_slice(),
            weight_chance,
            min: field("min")?,
            max: field("max")?,
            weight: weight_chance.max(1),
            force,
            fallback,
            hash,
        });
    }
    Ok(entries)
}
// Finish each compiled room once. The choices and rolls inside
// it have already been frozen into exact-length slices, including
// junk and nested bags. Keep the lookup tables mutable only while
// folding duplicate keys from the signed source.
impl Room {
    fn compact_room(&mut self) {
        self.containers.shrink_to_fit();
        self.shops.shrink_to_fit();
        self.info.shrink_to_fit();
    }
}
impl Distribution {
    fn extract(
        t: &Table, defs: &Definitions, rules: &Rules, listed: &mut HashSet<u16>,
    ) -> mlua::Result<Self> {
        let junk = t
            .raw_get::<Option<Table>>("junk")?
            .map(|v| Roll::extract_roll(&v, defs, rules, true, listed, 2))
            .transpose()?;
        Ok(Self {
            junk,
            regular: Roll::extract_roll(t, defs, rules, false, listed, 1)?,
            ignore_density: flag(t, "ignoreZombieDensity")?,
            fill_rand: t.raw_get::<Option<u32>>("fillRand")?.unwrap_or_default(),
        })
    }
}
impl Roll {
    fn extract_roll(
        t: &Table,
        defs: &Definitions,
        rules: &Rules,
        junk: bool,
        listed: &mut HashSet<u16>,
        depth: u8,
    ) -> mlua::Result<Self> {
        if depth > 16 {
            return Err(mlua::Error::runtime("nested distribution depth"));
        }
        let rolls = t.raw_get::<Option<f64>>("rolls")?.unwrap_or_default() as i32;
        let count = ((f64::from(rolls) * rules.rolls) as usize).max(1);
        let mut items = Vec::new();
        let mut script_items = Vec::new();
        if let Some(seq) = t.raw_get::<Option<Table>>("items")? {
            for i in (1..seq.raw_len()).step_by(2) {
                let Value::String(name) = seq.raw_get::<Value>(i)? else {
                    continue;
                };
                let chance = match seq.raw_get::<Value>(i + 1)? {
                    Value::Number(n) => n as f32,
                    Value::Integer(n) => n as f32,
                    _ => continue,
                };
                // Listing is independent of the sandbox multiplier
                // and removal list. Synthetic Empty aliases have no
                // direct script of their own to mark.
                let name = name.to_str()?;
                if let Some((id, definition, _, alias)) = defs.factory_item(&name)
                    && (alias || !definition.loot.obsolete)
                {
                    script_items.push((name.to_string().into_boxed_str(), chance));
                    if !alias {
                        listed.insert(id);
                    }
                }
                if let Some(item) = rules.candidate(defs, &name, chance, junk) {
                    items.push(item);
                }
            }
        }
        if count > 10000 || count.saturating_mul(items.len()) > 1_000_000 {
            return Err(mlua::Error::runtime("distribution roll budget"));
        }
        Ok(Self {
            count,
            items: items.into_boxed_slice(),
            script_items: script_items.into_boxed_slice(),
            script_rolls: rolls,
            no_auto_age: flag(t, "noAutoAge")?,
            default_inventory_loot: !t.contains_key("defaultInventoryLoot")?
                || flag(t, "defaultInventoryLoot")?,
            ignore_density: flag(t, "ignoreZombieDensity")?,
            fill_rand: t.raw_get::<Option<u32>>("fillRand")?.unwrap_or_default(),
            stash_chance: t.raw_get::<Option<i32>>("stashChance")?.unwrap_or_default(),
            only_one: flag(t, "onlyOne")?,
            shop: flag(t, "isShop")?,
            trash: flag(t, "isTrash")?,
            worn: flag(t, "isWorn")?,
            rotten: flag(t, "isRotten")?,
            cook: flag(t, "cookFood")?,
            can_burn: flag(t, "canBurn")?,
            max_map: t.raw_get::<Option<usize>>("maxMap")?.unwrap_or_default(),
            bags: t
                .raw_get::<Option<Table>>("bags")?
                .map(|v| Self::extract_roll(&v, defs, rules, false, listed, depth + 1).map(std::sync::Arc::new))
                .transpose()?,
        })
    }
}
// Every result belongs to the caller's VM. Never expose the
// distribution loader's environment or mutate a live roll.
impl Roll {
    pub(in crate::server) fn script_roll(&self, lua: &Lua) -> mlua::Result<Table> {
        let row = lua.create_table()?;
        row.raw_set("rolls", self.script_rolls)?;
        row.raw_set("fillRand", self.fill_rand)?;
        row.raw_set("maxMap", self.max_map)?;
        row.raw_set("stashChance", self.stash_chance)?;
        for (field, value) in [
            ("isShop", self.shop),
            ("noAutoAge", self.no_auto_age),
            ("ignoreZombieDensity", self.ignore_density),
            ("cookFood", self.cook),
            ("canBurn", self.can_burn),
            ("isTrash", self.trash),
            ("isWorn", self.worn),
            ("isRotten", self.rotten),
            ("onlyOne", self.only_one),
            ("defaultInventoryLoot", self.default_inventory_loot),
            ("procedural", false),
        ] {
            row.raw_set(field, value)?;
        }
        let items = lua.create_table()?;
        for (index, (name, chance)) in self.script_items.iter().enumerate() {
            let item = lua.create_table()?;
            item.raw_set("itemName", name.as_ref())?;
            item.raw_set("chance", *chance)?;
            items.raw_set(index + 1, item)?;
        }
        row.raw_set("items", items)?;
        if let Some(bag) = &self.bags {
            row.raw_set("bags", bag.script_roll(lua)?)?;
        }
        Ok(row)
    }
}
impl Distribution {
    pub(super) fn script_distribution(&self, lua: &Lua, junk: bool) -> mlua::Result<Option<Table>> {
        if junk {
            return self.junk.as_ref().map(|v| v.script_roll(lua)).transpose();
        }
        let row = self.regular.script_roll(lua)?;
        if let Some(extra) = &self.junk {
            row.raw_set("junk", extra.script_roll(lua)?)?;
        }
        Ok(Some(row))
    }
}
impl Picker {
    pub(super) fn script_container(
        &self,
        lua: &Lua,
        room: &str,
        kind: &str,
        name: Option<&str>,
        junk: bool,
    ) -> mlua::Result<Option<Table>> {
        let labels = &self.geography.config;
        let Some(room) = labels.lookup(room).and_then(|key| self.rooms.get(&key)) else {
            return Ok(None);
        };
        let Some(key) = labels.lookup(kind) else {
            return Ok(None);
        };
        let choices = match room.containers.get(&key) {
            Some(Source::Direct(dist)) => return dist.script_distribution(lua, junk),
            Some(Source::Procedural(choices)) => choices,
            None => return Ok(None),
        };
        if let Some(choice) = choices.iter().find(|c| Some(c.name.as_ref()) == name) {
            return self.lists[usize::from(choice.id) - 1].script_distribution(lua, junk);
        }
        if junk {
            return Ok(None);
        }
        // An unmatched procedure returns the containing
        // descriptor. Selection here must not consume a roll.
        let row = lua.create_table()?;
        row.raw_set("procedural", true)?;
        row.raw_set("isShop", room.shops.contains(&key))?;
        row.raw_set("defaultInventoryLoot", true)?;
        row.raw_set("items", lua.create_table()?)?;
        for field in ["rolls", "maxMap", "fillRand", "stashChance"] {
            row.raw_set(field, 0)?;
        }
        let entries = lua.create_table()?;
        for (index, choice) in choices.iter().enumerate() {
            let entry = lua.create_table()?;
            entry.raw_set("name", choice.name.as_ref())?;
            entry.raw_set("min", choice.min)?;
            entry.raw_set("max", choice.max)?;
            entry.raw_set("weightChance", choice.weight_chance)?;
            for (field, values) in &choice.predicates {
                let names = values.trim_end_matches(';').split(';');
                entry.raw_set(*field, lua.create_sequence_from(names)?)?;
            }
            entries.raw_set(index + 1, entry)?;
        }
        row.raw_set("proceduralItems", entries)?;
        Ok(Some(row))
    }
}
