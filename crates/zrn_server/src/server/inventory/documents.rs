//! v251 paper items. The client can propose text and map symbols, never
//! a map identity, read progress, a recipe list, a skill or a lock owner.
use super::*;

// Keep space for the base item, title, lock and field packet. A full
// forty-page journal of 1,200 ASCII characters per page fits this envelope.
// Bags and complete character projections enforce their own final budgets.
pub(super) const MAX_BODY: usize = 48 * 1024;
pub(super) const MAX_CONTENT: usize = MAX_BODY - 512;
pub(super) const WORDS: i32 = (MAX_CONTENT / 8) as i32;

#[derive(Clone)]
pub(in crate::server) struct Book {
    pub pages: i32,
    pub read: i32,
    pub writable: bool,
    pub limit: u8,
    pub skill: String,
    pub level: i32,
    pub levels: i32,
    pub style: Option<String>,
    pub recipes: Option<Vec<String>>,
    pub notes: Vec<String>,
    pub locked_by: Option<String>,
    pub boredom: f32,
    pub stress: f32,
    pub unhappy: f32,
    override_recipes: bool,
}
impl Default for Book {
    fn default() -> Self {
        Self {
            pages: -1,
            read: 0,
            writable: false,
            limit: 0,
            skill: String::new(),
            level: -1,
            levels: 1,
            style: None,
            recipes: None,
            notes: Vec::new(),
            locked_by: None,
            boredom: 0.,
            stress: 0.,
            unhappy: 0.,
            override_recipes: false,
        }
    }
}
impl Book {
    pub(super) fn field(&mut self, key: &str, value: &str) -> Option<()> {
        match key {
            "ItemType" if value == "base:literature" => (),
            "NumberOfPages" => self.pages = value.parse().ok()?,
            "LvlSkillTrained" => self.level = value.parse().ok()?,
            "NumLevelsTrained" => self.levels = value.parse().ok()?,
            "SkillTrained" => self.skill = value.to_owned(),
            "PageToWrite" => self.limit = value.parse().ok()?,
            "ReadType" => self.style = Some(value.to_owned()),
            "CanBeWrite" => self.writable = value.eq_ignore_ascii_case("true"),
            "LearnedRecipes" => {
                self.recipes = Some(
                    value
                        .trim_end_matches(';')
                        .split(';')
                        .map(|s| crate::server::strings::trimmed(s).to_owned())
                        .collect(),
                )
            }
            "BoredomChange" => self.boredom = value.parse().ok()?,
            "StressChange" => self.stress = value.parse::<f32>().ok()? / 100.,
            "UnhappyChange" => self.unhappy = value.parse().ok()?,
            "Icon" | "Weight" | "StaticModel" | "WorldStaticModel" | "Tooltip"
            | "DoubleClickRecipe" => (),
            _ => return None,
        }
        Some(())
    }
    fn width(&self) -> usize {
        match self.pages {
            ..=126 => 1,
            127..=32766 => 2,
            _ => 4,
        }
    }
    pub(super) fn encode(&self, b: &mut Vec<u8>) {
        let width = self.width();
        let mut flags: u16 = if self.pages == -1 {
            0
        } else {
            match width {
                1 => 1,
                2 => 3,
                _ => 5,
            }
        };
        if self.read != 0 {
            flags |= 8;
        }
        if self.writable {
            flags |= 16;
        }
        if !self.notes.is_empty() {
            flags |= 32;
        }
        if self.locked_by.is_some() {
            flags |= 64;
        }
        if self.override_recipes {
            flags |= 128;
        }
        b.extend(flags.to_be_bytes());
        if self.pages != -1 {
            b.extend(&self.pages.to_be_bytes()[4 - width..]);
        }
        if self.read != 0 {
            b.extend(&self.read.to_be_bytes()[4 - width..]);
        }
        if !self.notes.is_empty() {
            b.extend((self.notes.len() as u32).to_be_bytes());
            for note in &self.notes {
                stock::utf(b, note.as_bytes());
            }
        }
        if let Some(owner) = &self.locked_by {
            stock::utf(b, owner.as_bytes());
        }
        if self.override_recipes
            && let Some(recipes) = &self.recipes
        {
            b.extend((recipes.len() as u16).to_be_bytes());
            for recipe in recipes {
                stock::utf(b, recipe.as_bytes());
            }
        }
    }
    pub(super) fn decode(&self, mut b: &[u8]) -> Option<Self> {
        let mut out = self.clone();
        let flags = short(&mut b)?;
        if flags & !0xff != 0 || (flags & 16 != 0) != self.writable {
            return None;
        }
        let width = match flags & 7 {
            0 | 1 => 1,
            3 => 2,
            5 => 4,
            _ => return None,
        };
        let number = |b: &mut &[u8]| -> Option<i32> {
            Some(match width {
                1 => byte(b)? as i8 as i32,
                2 => short(b)? as i16 as i32,
                _ => stock::int(b)? as i32,
            })
        };
        out.pages = if flags & 1 != 0 { number(&mut b)? } else { -1 };
        if out.pages != self.pages || out.width() != width {
            return None;
        }
        if flags & 8 != 0 {
            out.read = number(&mut b)?;
            if !(0..=out.pages.max(0)).contains(&out.read) && !(out.pages == -1 && out.read == -1) {
                return None;
            }
        }
        if flags & 32 != 0 {
            let count = stock::int(&mut b)?;
            if count > u32::from(out.limit.max(1)) {
                return None;
            }
            out.notes = notes(&mut b, count as u8)?;
            if !out.writable && out.notes.iter().any(|s| !s.is_empty()) {
                return None;
            }
        }
        if flags & 64 != 0 {
            let owner = std::str::from_utf8(stock::text(&mut b, 128)?).ok()?;
            if !out.writable || owner.is_empty() || owner.chars().any(char::is_control) {
                return None;
            }
            out.locked_by = Some(owner.to_owned());
        }
        if flags & 128 != 0 {
            let count = short(&mut b)?;
            if count > 64 {
                return None;
            }
            let mut recipes = Vec::new();
            for _ in 0..count {
                recipes.push(
                    std::str::from_utf8(stock::text(&mut b, 256)?)
                        .ok()?
                        .to_owned(),
                );
            }
            out.recipes = Some(recipes);
            out.override_recipes = true;
        }
        b.is_empty().then_some(out)
    }
}
fn byte(b: &mut &[u8]) -> Option<u8> {
    let (&n, tail) = b.split_first()?;
    *b = tail;
    Some(n)
}
fn short(b: &mut &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([byte(b)?, byte(b)?]))
}
fn text(b: &mut &[u8], limit: usize) -> Option<String> {
    let s = std::str::from_utf8(stock::text(b, limit)?).ok()?;
    s.chars()
        .all(|c| {
            matches!(c, '\r' | '\n' | '\t')
                || !c.is_control()
                    && !matches!(c,'<'|'>'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .then(|| s.to_owned())
}
pub(super) fn notes(b: &mut &[u8], count: u8) -> Option<Vec<String>> {
    if count > 40 {
        return None;
    }
    let before = b.len();
    let pages: Vec<_> = (0..count)
        .map(|_| {
            let page = text(b, 3600)?;
            (page.encode_utf16().count() <= 1200).then_some(page)
        })
        .collect::<Option<_>>()?;
    (before - b.len() < MAX_CONTENT).then_some(pages)
}
#[derive(Clone, PartialEq, Eq)]
pub(in crate::server) struct PaperMap {
    pub id: String,
    pub count: u32,
    pub symbols: Vec<Symbol>,
    pub(super) data: Vec<u8>,
}
// Retain the exact finite float payload, including negative zero, for
// comparisons with an earlier proposal and lossless item serialization.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::server) struct Symbol {
    pub geometry: [u32; 6],
    pub rgba: [u8; 4],
    pub collide: bool,
    pub flags: u8,
    pub zoom: [u32; 2],
    pub label: String,
    pub layer: Option<String>,
    pub translated: bool,
}
fn identifier(b: &mut &[u8]) -> Option<String> {
    let s = text(b, 96)?;
    (!s.is_empty()
        && s.bytes()
            .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'_' | b'-' | b' ')))
    .then_some(s)
}
fn scalar(b: &mut &[u8], lo: f32, hi: f32) -> Option<u32> {
    let v = f32::from_bits(stock::int(b)?);
    (lo..=hi).contains(&v).then_some(v.to_bits())
}
impl Symbol {
    pub(in crate::server) fn read_layers(b: &mut &[u8]) -> Option<Vec<String>> {
        let count = byte(b)?;
        (0..count).map(|_| identifier(b)).collect()
    }
    pub(in crate::server) fn read_symbol(
        b: &mut &[u8],
        layers: &[String],
        legacy: bool,
    ) -> Option<Self> {
        let kind = byte(b)?;
        let geometry = [
            scalar(b, 0., 32768.)?,
            scalar(b, 0., 32768.)?,
            scalar(b, 0., 1.)?,
            scalar(b, 0., 1.)?,
            scalar(b, 0.001, 32.)?,
            if legacy { 0 } else { scalar(b, -360., 360.)? },
        ];
        let rgba = stock::int(b)?.to_be_bytes();
        let collide = byte(b)?;
        if collide > 1 {
            return None;
        }
        let flags = if legacy { 2 } else { byte(b)? };
        if flags & !15 != 0 {
            return None;
        }
        let mut zoom = [0, 24f32.to_bits()];
        for (slot, bit) in [4, 8].into_iter().enumerate() {
            if flags & bit != 0 {
                zoom[slot] = scalar(b, 0., 24.)?;
            }
        }
        let (label, layer, translated) = match kind {
            0 => {
                let label = text(b, 1024)?;
                let translated = byte(b)?;
                if translated > 1 {
                    return None;
                }
                let layer = if legacy {
                    "text-note".to_owned()
                } else {
                    layers.get(usize::from(byte(b)?))?.clone()
                };
                (label, Some(layer), translated == 1)
            }
            1 => (identifier(b)?, None, false),
            _ => return None,
        };
        Some(Self {
            geometry,
            rgba,
            collide: collide != 0,
            flags,
            zoom,
            label,
            layer,
            translated,
        })
    }
    // Preserve the original bits on bound paper images. When loading a
    // new symbol instance the Java setter wraps in single precision.
    pub(in crate::server) fn rotation(&self) -> f32 {
        let degrees = f32::from_bits(self.geometry[5]);
        let turns = (degrees.abs() / 360.).fract();
        if degrees < 0. {
            (1. - turns) * 360.
        } else {
            turns * 360.
        }
    }
    pub(in crate::server) fn write_symbol(
        &self,
        out: &mut Vec<u8>,
        layers: &[String],
    ) -> Option<()> {
        out.push(u8::from(self.layer.is_none()));
        for coordinate in &self.geometry[..5] {
            out.extend(coordinate.to_be_bytes());
        }
        out.extend(self.rotation().to_be_bytes());
        out.extend(self.rgba);
        let mut flags = self.flags & 3;
        if f32::from_bits(self.zoom[0]) != 0. {
            flags |= 4;
        }
        if f32::from_bits(self.zoom[1]) != 24. {
            flags |= 8;
        }
        out.extend([u8::from(self.collide), flags]);
        for (bound, bit) in self.zoom.into_iter().zip([4, 8]) {
            if flags & bit != 0 {
                out.extend(bound.to_be_bytes());
            }
        }
        stock::utf(out, self.label.as_bytes());
        if let Some(layer) = &self.layer {
            let index = layers.iter().position(|font| font == layer)?;
            out.extend([u8::from(self.translated), u8::try_from(index).ok()?]);
        }
        Some(())
    }
}
impl PaperMap {
    pub(super) fn empty(id: &str, b: &mut Vec<u8>) {
        stock::utf(b, id.as_bytes());
        b.extend([0, 2, 0, 0, 0, 0, 0]);
    }
    // Only a bound item may supply version 1. Peers and control records
    // always use the current layout written by WorldMapSymbols.save.
    pub(super) fn decode_map(data: &[u8]) -> Option<Self> {
        Self::decode_symbols(data, true)
    }
    pub(super) fn decode_edit(data: &[u8]) -> Option<Self> {
        Self::decode_symbols(data, false)
    }
    fn decode_symbols(data: &[u8], original: bool) -> Option<Self> {
        if data.len() > MAX_CONTENT {
            return None;
        }
        let mut b = data;
        let id = identifier(&mut b)?;
        let legacy = match short(&mut b)? {
            1 if original => true,
            2 => false,
            _ => return None,
        };
        let layers = if legacy {
            Vec::new()
        } else {
            Symbol::read_layers(&mut b)?
        };
        let count = stock::int(&mut b)?;
        // Even a v1 text symbol with an empty label consumes 29 bytes.
        if count as usize > b.len() / if legacy { 29 } else { 34 } {
            return None;
        }
        let mut symbols = Vec::with_capacity(count as usize);
        for _ in 0..count {
            symbols.push(Symbol::read_symbol(&mut b, &layers, legacy)?);
        }
        if !b.is_empty() {
            return None;
        }
        let data = if legacy {
            Self::upgrade_symbols(&id, &symbols)?
        } else {
            data.to_vec()
        };
        Some(Self {
            id,
            count,
            symbols,
            data,
        })
    }
    // The prepared group stays byte-exact. A field reply for an older map
    // uses one shared default text layer and the new geometry defaults.
    fn upgrade_symbols(id: &str, symbols: &[Symbol]) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        stock::utf(&mut out, id.as_bytes());
        let layers: Vec<_> = symbols
            .iter()
            .find_map(|s| s.layer.clone())
            .into_iter()
            .collect();
        out.extend([0, 2, layers.len() as u8]);
        for layer in &layers {
            stock::utf(&mut out, layer.as_bytes());
        }
        out.extend((symbols.len() as u32).to_be_bytes());
        for s in symbols {
            s.write_symbol(&mut out, &layers)?;
            if out.len() > MAX_CONTENT {
                return None;
            }
        }
        Some(out)
    }
}
