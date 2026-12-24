//! Container overlays depend on the furniture sprite and the physical root
//! count. Resolve the room variant once, then derive every image from the
//! corresponding committed inventory, including on restart.
use super::*;
use mlua::{ChunkMode, Lua, LuaOptions, StdLib, Table};
use ring::digest::{Context, SHA256, digest};
use std::io::Read;
use std::sync::Arc;

const WORLD_FILLER: [u8; 32] = [
    0x05, 0xb9, 0xb5, 0xc9, 0xc0, 0x4c, 0xd7, 0x06, 0xb6, 0x7e, 0xd6, 0xf3, 0x92, 0xd4, 0x4f, 0x64,
    0x07, 0xd1, 0x86, 0xc5, 0x8d, 0x19, 0x81, 0x4c, 0xe5, 0xc6, 0x3b, 0x09, 0xec, 0xc0, 0x87, 0xa3,
];

#[derive(Default)]
pub(super) struct Index(HashMap<u32, Vec<(String, Style)>>);

#[derive(Clone)]
pub(in crate::server::inventory) struct Style {
    many: Arc<str>,
    few: Option<Arc<str>>,
}
impl Style {
    pub(in crate::server::inventory) fn image(&self, count: usize) -> Arc<str> {
        match count {
            0 => Arc::from(""),
            1..=6 => self.few.as_ref().unwrap_or(&self.many).clone(),
            _ => self.many.clone(),
        }
    }
}
impl Index {
    pub(super) fn bind(&self, h: &mut Context) {
        if !self.0.is_empty() {
            h.update(b"stock-loot-container-overlays-v1");
            h.update(&WORLD_FILLER);
        }
    }
    pub(super) fn load(base: &Path, sprites: Option<&HashMap<String, u32>>) -> io::Result<Self> {
        let file = base.join("WorldFiller.lua");
        if !file.try_exists()? {
            return Ok(Self::default());
        }
        let sprites = sprites.ok_or_else(|| {
            io::Error::other("stock-loot WorldFiller requires newtiledefinitions.tiles")
        })?;
        let mut bytes = Vec::new();
        std::fs::File::open(file)?
            .take(1 << 20)
            .read_to_end(&mut bytes)?;
        if digest(&SHA256, &bytes).as_ref() != WORLD_FILLER {
            return Err(io::Error::other("wrong stock-loot WorldFiller"));
        }
        Self::parse_overlays(&bytes, sprites)
            .map_err(|e| io::Error::other(format!("stock-loot WorldFiller: {e}")))
    }
    fn parse_overlays(bytes: &[u8], sprites: &HashMap<String, u32>) -> mlua::Result<Self> {
        // The signed data file returns its table directly when TILEZED is
        // set. Give it no host globals or script callbacks.
        let lua = Lua::new_with(StdLib::NONE, LuaOptions::default())?;
        lua.set_memory_limit(16 << 20)?;
        let env = lua.create_table()?;
        env.raw_set("TILEZED", true)?;
        let map = lua
            .load(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .set_name("WorldFiller")
            .set_environment(env)
            .set_mode(ChunkMode::Text)
            .eval::<Table>()?;
        if map.raw_get::<u32>("VERSION")? != 1 {
            return Err(mlua::Error::runtime("unexpected overlay version"));
        }
        map.raw_remove("VERSION")?;
        let mut index = Self::default();
        for pair in map.pairs::<String, Table>() {
            let (name, entries) = pair?;
            let Some(&id) = sprites.get(&name) else {
                continue;
            };
            let mut variants = Vec::new();
            for row in entries.sequence_values::<Table>() {
                let row = row?;
                let tiles = row.raw_get::<Table>("tiles")?;
                let tile = |i| -> mlua::Result<Option<Arc<str>>> {
                    let Some(name) = tiles.raw_get::<Option<String>>(i)? else {
                        return Ok(None);
                    };
                    if name.trim().is_empty() || name.eq_ignore_ascii_case("none") {
                        return Ok(None);
                    }
                    if !name.is_ascii() || name.len() > 256 {
                        return Err(mlua::Error::runtime("invalid overlay name"));
                    }
                    Ok(Some(Arc::from(name)))
                };
                let style = Style {
                    many: tile(1)?.unwrap_or_default(),
                    few: tile(2)?,
                };
                variants.push((row.raw_get::<String>("name")?, style));
            }
            if variants.is_empty() || index.0.insert(id, variants).is_some() {
                return Err(mlua::Error::runtime("invalid overlay variants"));
            }
        }
        if index.0.is_empty() {
            return Err(mlua::Error::runtime("no supported container sprites"));
        }
        Ok(index)
    }
}
impl Picker {
    pub(in crate::server) fn has_overlays(&self) -> bool {
        !self.overlays.0.is_empty()
    }
    pub(in crate::server::inventory) fn overlay_style(
        &self,
        sprite: u32,
        room: Option<&str>,
        tile: (i32, i32, i32),
    ) -> Option<Style> {
        let entries = self.overlays.0.get(&sprite)?;
        let choose = |room: &str| {
            let mut options = entries.iter().filter(|(r, _)| r.eq_ignore_ascii_case(room));
            let count = options.clone().count();
            let i = location_index(tile, count);
            options.nth(i).map(|(_, style)| style.clone())
        };
        room.and_then(choose).or_else(|| choose("other"))
    }
}

impl Picker {
    // Expose signed lookups by the same unambiguous sprite names
    // used by the square projection. Custom overlay overrides can
    // replace VM results without changing a durable furniture image.
    pub(super) fn script_overlay_settings(
        self: &Arc<Self>, lua: &Lua, settings: &Table,
    ) -> mlua::Result<()> {
        use std::collections::{BTreeMap, BTreeSet};
        let mut names = BTreeMap::new();
        let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (id, rows) in &self.overlays.0 {
            let Some((name, _)) = self.script_tile(*id) else { continue };
            names.insert(name.to_owned(), *id);
            for (_, style) in rows {
                for sprite in [style.few.as_deref(), Some(style.many.as_ref())].into_iter().flatten() {
                    if !sprite.is_empty() {
                        reverse.entry(sprite.to_owned()).or_default().insert(name.to_owned());
                    }
                }
            }
        }
        let index = Arc::new(names);
        let labels = Arc::clone(&index);
        settings.raw_set("hasOverlay", lua.create_function(move |_, name: String| {
            Ok(labels.contains_key(&name))
        })?)?;
        settings.raw_set("underlay", lua.create_function(move |lua, name: String| {
            reverse.get(&name).map(|rows| {
                lua.create_sequence_from(rows.iter().map(String::as_str))
            }).transpose()
        })?)?;
        let catalog = Arc::clone(self);
        settings.raw_set("overlay", lua.create_function(
            move |_, (name, room, x, y, z, n): (String, String, i32, i32, i32, u32)| {
                let style = index.get(&name)
                    .and_then(|&id| catalog.overlay_style(id, Some(&room), (x, y, z)));
                Ok(style.map(|s| s.image(n as usize).to_string()).filter(|v| !v.is_empty()))
            },
        )?)?;
        settings.raw_set("locationRoll", lua.create_function(
            |_, (x, y, z, count): (i32, i32, i32, u32)| {
                if count == 0 || count > 8192 {
                    return Err(mlua::Error::runtime("invalid overlay count"));
                }
                Ok(location_index((x, y, z), count as usize) + 1)
            },
        )?)?;
        Ok(())
    }
}

// LocationRNG reseeds for every lookup. Only the first xoroshiro sum is
// observed, so no shared generator state or stream advancement is needed.
fn location_index((x, y, z): (i32, i32, i32), count: usize) -> usize {
    fn mix(mut v: u64) -> u64 {
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        v ^ (v >> 31)
    }
    const STEP: u64 = 0x9e37_79b9_7f4a_7c15;
    let seed = ((z as u64) << 16) | ((y as u64) << 32) | x as u64;
    let first = seed.wrapping_add(STEP);
    let roll = mix(first).wrapping_add(mix(first.wrapping_add(STEP))) as u32;
    ((u64::from(roll >> 1) * count as u64) >> 31) as usize
}
