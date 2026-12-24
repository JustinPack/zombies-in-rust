//! Portable, battery-powered radio equipment. The dictionary decides which
//! script applies. Presets and localized labels come from the bound world.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
const PIN: &str = "be9831c2b3fbd8feb65ed46ec302de521dcbeb3fc8fe4b35422470ca44140d3a";
const GROUPS: [&str; 4] = ["Emergency", "Radio", "Amateur", "Military"];
const LOW: i64 = (1 << 20) - 1;
#[derive(Clone)]
pub(in crate::server) struct Station {
    pub group: usize,
    pub name: String,
    pub frequency: u32,
}
pub(in crate::server) struct Catalog {
    pub stations: Vec<Station>,
    labels: BTreeMap<String, String>,
    digest: Option<[u8; 32]>,
}
fn label(s: &str, limit: usize) -> bool {
    !s.is_empty() && s.len() <= limit && s.trim() == s && !s.chars().any(char::is_control)
}
impl Catalog {
    pub(super) fn load(dir: &std::path::Path, files: &mut Vec<String>) -> io::Result<Option<Self>> {
        let path = dir.join("radio.txt");
        let companion = dir.join("radio-labels.txt");
        if !path.try_exists()? {
            return if companion.try_exists()? {
                Err(invalid())
            } else {
                Ok(None)
            };
        }
        let mut data = String::new();
        std::fs::File::open(path)?
            .take(1 << 20)
            .read_to_string(&mut data)?;
        let h = ring::digest::digest(&SHA256, data.as_bytes());
        if !h
            .as_ref()
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&PIN[2 * i..2 * i + 2], 16) == Ok(*b))
        {
            return Err(io::Error::other(
                "stock-items: unexpected radio definitions",
            ));
        }
        files.push(data);
        let mut result = Self {
            stations: Vec::new(),
            labels: BTreeMap::new(),
            digest: None,
        };
        if companion.try_exists()? {
            let mut s = String::new();
            std::fs::File::open(companion)?
                .take(16385)
                .read_to_string(&mut s)?;
            let mut lines = s.lines();
            if s.len() > 16384 || lines.next() != Some("PZ-RADIO-LABELS-251.1") {
                return Err(invalid());
            }
            for row in lines {
                let (key, name) = row.split_once('\t').ok_or_else(invalid)?;
                if !label(name, 64)
                    || result
                        .labels
                        .insert(key.to_owned(), name.to_owned())
                        .is_some()
                {
                    return Err(invalid());
                }
            }
            if result.labels.is_empty() {
                return Err(invalid());
            }
            result.digest = Some(
                ring::digest::digest(&SHA256, s.as_bytes())
                    .as_ref()
                    .try_into()
                    .unwrap(),
            );
        }
        Ok(Some(result))
    }
    pub(super) fn bind(&self, h: &mut Context) {
        h.update(b"stock-radio-v1");
        h.update(PIN.as_bytes());
        if let Some(digest) = self.digest {
            h.update(b"stock-radio-labels-v1");
            h.update(&digest)
        }
    }
    fn read_channels(&mut self, frame: &[u8]) -> Option<()> {
        // Use the very same prepared station names and frequencies delivered
        // in packet 294. Other categories never enter portable radio presets.
        let mut used = BTreeSet::new();
        let _ = crate::server::wave::stations(frame, |category, frequency, name| {
            let group = GROUPS.iter().position(|g| g.as_bytes() == category);
            if let Some(group) = group {
                let name = std::str::from_utf8(name).ok()?;
                if !label(name, 128) || !used.insert(frequency) {
                    return None;
                }
                self.stations.push(Station {
                    group,
                    frequency,
                    name: name.to_owned(),
                });
            }
            Some(())
        })?;
        self.stations.sort_by_key(|s| s.group);
        Some(())
    }
    fn attach(&self, defs: &mut Definitions) -> io::Result<()> {
        if !defs.entries.values().any(|d| d.radio.is_some()) {
            return Err(invalid());
        }
        for (key, name) in &self.labels {
            let id = defs.registry(key).ok_or_else(invalid)?;
            let spec = defs
                .entries
                .get_mut(&id)
                .and_then(|d| d.radio.as_mut())
                .ok_or_else(invalid)?;
            if spec.label.replace(name.clone()).is_some() {
                return Err(invalid());
            }
            spec.stations = self
                .stations
                .iter()
                .filter(|s| {
                    spec.accepts(s.frequency)
                        && (s.group != 2 || spec.two_way)
                        && (s.group != 3 || spec.high)
                })
                .cloned()
                .collect();
            if spec.stations.len() > 40 {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
impl Definitions {
    pub(in crate::server) fn radio_stations(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let rows = lua.create_table()?;
        if let Some(catalog) = &self.radios {
            for (i, station) in catalog.stations.iter().enumerate() {
                let row = lua.create_table_with_capacity(3, 0)?;
                row.raw_set(1, GROUPS[station.group])?;
                row.raw_set(2, station.frequency)?;
                row.raw_set(3, station.name.as_str())?;
                rows.raw_set(i + 1, row)?;
            }
        }
        Ok(rows)
    }
    pub(in crate::server) fn bind_radio_channels(
        &mut self,
        assets: &crate::server::Assets,
    ) -> io::Result<()> {
        if let Some(mut catalog) = self.radios.take() {
            if !catalog.labels.is_empty() {
                catalog
                    .read_channels(&assets.radio_channels())
                    .ok_or_else(invalid)?;
            }
            catalog.attach(self)?;
            self.radios = Some(catalog);
        }
        Ok(())
    }
}
#[derive(Clone, Default)]
pub(in crate::server) struct Spec {
    pub sprite: String,
    pub two_way: bool,
    pub transmit: u32,
    pub microphone: u32,
    pub base: f32,
    pub high: bool,
    pub min: u32,
    pub max: u32,
    pub use_delta: f32,
    pub script_delta: f32,
    pub media: i8,
    pub no_transmit: bool,
    portable: bool,
    battery: bool,
    exclude: bool,
    label: Option<String>,
    stations: Vec<Station>,
}
impl Spec {
    pub(super) fn new() -> Self {
        Self {
            media: -1,
            ..Self::default()
        }
    }
    pub(super) fn field(&mut self, key: &str, value: &str) -> Option<()> {
        match key {
            "ItemType" if value == "base:radio" => (),
            "WorldObjectSprite" => self.sprite = value.to_owned(),
            "TwoWay" => self.two_way = value.parse().ok()?,
            "TransmitRange" => self.transmit = value.parse().ok()?,
            "MicRange" => self.microphone = value.parse().ok()?,
            "BaseVolumeRange" => self.base = value.parse().ok()?,
            "IsHighTier" => self.high = value.parse().ok()?,
            "IsPortable" => self.portable = value.parse().ok()?,
            "MinChannel" => self.min = value.parse().ok()?,
            "MaxChannel" => self.max = value.parse().ok()?,
            "UseDelta" => {
                self.script_delta = value.parse::<f32>().ok()?;
                self.use_delta = self.script_delta / 60.;
            }
            "UsesBattery" => self.battery = value.parse().ok()?,
            "AcceptMediaType" => self.media = value.parse().ok()?,
            "NoTransmit" => self.no_transmit = value.parse().ok()?,
            "IsTelevision" | "DisappearOnUse" | "UseWhileEquipped" => {
                self.exclude |= value.parse::<bool>().ok()?
            }
            "Weight"
            | "Icon"
            | "Tooltip"
            | "StaticModel"
            | "WorldStaticModel"
            | "AttachmentType"
            | "Researchablerecipes" => (),
            _ => self.exclude = true,
        }
        Some(())
    }
    pub(super) fn supported(&self, name: &str, catalog: Option<&Catalog>) -> bool {
        // The stock portable CD player skips ReadFromWorldSprite. An
        // explicit authenticated label opts in to this sprite-less variant.
        let sprite = if self.no_transmit {
            name == "CDplayer"
                && self.sprite.is_empty()
                && self.media == 0
                && !self.two_way
                && self.transmit == 0
                && catalog.is_some_and(|c| c.labels.contains_key("Base.CDplayer"))
        } else {
            crate::server::strings::nonblank(Some(&self.sprite)).is_some()
        };
        !self.exclude
            && self.battery
            && self.portable
            && sprite
            && self.min >= 200
            && self.min % 200 == 0
            && self.max > self.min
            && self.max <= 1_000_000
            && self.base > 0.
            && self.use_delta > 0.
    }
    pub(in crate::server::inventory) fn enabled(&self) -> bool {
        self.label.is_some()
    }
    pub(in crate::server) fn accepts(&self, n: u32) -> bool {
        (self.min..=self.max).contains(&n)
    }
    fn chance(&self, group: usize) -> u32 {
        match group {
            3 => 10,
            0 if self.high => 800,
            _ if self.two_way => 100,
            0 => 300,
            _ => 800,
        }
    }
    pub(in crate::server::inventory) fn draw(
        d: &Definition,
        rng: &mut loot::Random,
    ) -> io::Result<Option<i64>> {
        let Some(s) = d.radio.as_ref() else {
            return Ok(None);
        };
        if !s.enabled() {
            return Ok(None);
        }
        let mut mask = 0i64;
        let mut selected = Vec::new();
        let mut names = BTreeSet::new();
        for (i, p) in s.stations.iter().enumerate() {
            if rng.below(1000)? < s.chance(p.group) && selected.len() < 10 && names.insert(&p.name)
            {
                mask |= 1i64 << i;
                selected.push(p.frequency);
            }
        }
        let frequency = if selected.is_empty() {
            let n = s.min + rng.below(s.max - s.min)?;
            n - n % 200
        } else {
            selected[rng.below(selected.len() as u32)? as usize]
        };
        Ok(Some((mask << 20) | i64::from(frequency)))
    }
    pub(in crate::server::inventory) fn initial(
        defs: &Definitions,
        registry: u16,
        id: i32,
        condition: u8,
        draw: i64,
    ) -> Option<Vec<u8>> {
        let d = defs.loot_definition(registry)?;
        let s = d.radio.as_ref()?;
        let mask = draw >> 20;
        let channel = (draw & LOW) as u32;
        if id <= 0
            || condition > d.maximum
            || mask >> s.stations.len() != 0
            || mask.count_ones() > 10
            || !s.accepts(channel)
        {
            return None;
        }
        let selected: Vec<_> = s
            .stations
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (mask & (1 << i) != 0).then_some(p))
            .collect();
        if selected.is_empty() {
            if channel >= s.max || channel % 200 != 0 {
                return None;
            }
        } else if !selected.iter().any(|p| p.frequency == channel) {
            return None;
        }
        let mut out = registry.to_be_bytes().to_vec();
        out.push(255);
        out.extend(id.to_be_bytes());
        if condition == d.maximum {
            out.push(0x40)
        } else {
            out.extend([0x44, condition])
        }
        out.extend(0x0200_0000u32.to_be_bytes());
        stock::utf(&mut out, s.sprite.as_bytes());
        out.extend([0, 1]);
        stock::utf(&mut out, s.label.as_deref()?.as_bytes());
        out.push(s.two_way as u8);
        out.extend(s.transmit.to_be_bytes());
        out.extend(s.microphone.to_be_bytes());
        out.push(0);
        out.extend(s.base.to_be_bytes());
        out.extend(1f32.to_be_bytes());
        out.extend([1, 0, s.high as u8, 0]);
        out.extend(channel.to_be_bytes());
        out.extend(s.min.to_be_bytes());
        out.extend(s.max.to_be_bytes());
        out.extend([1, 1]);
        out.extend(1f32.to_be_bytes());
        out.extend(s.use_delta.to_be_bytes());
        out.extend((-1i32).to_be_bytes());
        out.push(1);
        out.extend(10u32.to_be_bytes());
        out.extend(mask.count_ones().to_be_bytes());
        for p in selected {
            stock::utf(&mut out, p.name.as_bytes());
            out.extend(p.frequency.to_be_bytes());
        }
        out.extend([255, 255, s.media as u8, 0, u8::from(s.no_transmit)]);
        defs.describe(&out)?.radio?;
        Some(out)
    }
}

// Offset is measured from the end so mutable base fields may grow independently.
#[derive(Clone, Debug)]
pub(in crate::server) struct State {
    pub name: String,
    pub muted: bool,
    pub volume: f32,
    pub on: bool,
    pub channel: u32,
    pub battery: bool,
    pub power: f32,
    pub headphones: i32,
    pub presets: Vec<(String, u32)>,
    pub media_index: Option<i16>,
    no_transmit: bool,
    tail: usize,
}
fn flag(b: &mut &[u8]) -> Option<bool> {
    match byte(b)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
fn unit(b: &mut &[u8]) -> Option<f32> {
    let f = f32::from_bits(stock::int(b)?);
    (0.0..=1.0).contains(&f).then_some(f)
}
fn string(b: &mut &[u8], limit: usize) -> Option<String> {
    let s = std::str::from_utf8(stock::text(b, limit)?).ok()?;
    label(s, limit).then(|| s.to_owned())
}
impl State {
    pub(super) fn decode(s: &Spec, mut b: &[u8]) -> Option<Self> {
        if stock::text(&mut b, 128)? != s.sprite.as_bytes() || flag(&mut b)? || !flag(&mut b)? {
            return None;
        }
        let name = string(&mut b, 128)?;
        if flag(&mut b)? != s.two_way
            || stock::int(&mut b)? != s.transmit
            || stock::int(&mut b)? != s.microphone
        {
            return None;
        }
        let muted = flag(&mut b)?;
        if stock::int(&mut b)? != s.base.to_bits() {
            return None;
        }
        let tail = b.len();
        let volume = unit(&mut b)?;
        if !flag(&mut b)? || flag(&mut b)? || flag(&mut b)? != s.high {
            return None;
        }
        let on = flag(&mut b)?;
        let channel = stock::int(&mut b)?;
        if !s.accepts(channel)
            || stock::int(&mut b)? != s.min
            || stock::int(&mut b)? != s.max
            || !flag(&mut b)?
        {
            return None;
        }
        let battery = flag(&mut b)?;
        let power = unit(&mut b)?;
        if !battery && power != 0.
            || on && power <= 0.
            || stock::int(&mut b)? != s.use_delta.to_bits()
        {
            return None;
        }
        let headphones = stock::int(&mut b)? as i32;
        if !(-1..=1).contains(&headphones) {
            return None;
        }
        let mut presets = Vec::new();
        if flag(&mut b)? {
            if stock::int(&mut b)? != 10 {
                return None;
            }
            let count = stock::int(&mut b)?;
            if count > 10 {
                return None;
            }
            for _ in 0..count {
                let text = string(&mut b, 128)?;
                let frequency = stock::int(&mut b)?;
                if !s.accepts(frequency)
                    || presets.iter().any(|(n, f)| n == &text || *f == frequency)
                {
                    return None;
                }
                presets.push((text, frequency));
            }
        }
        let media_index = if b == [255, 255, s.media as u8, 0, u8::from(s.no_transmit)] {
            None
        } else {
            let index = i16::from_be_bytes(take(&mut b, 2)?.try_into().ok()?);
            if s.media != 0 || index < 0 || !b.starts_with(&[0, 1]) {
                return None;
            }
            b = &b[2..];
            if stock::text(&mut b, 64)? != b"Base.Disc_Retail" || b != [u8::from(s.no_transmit)] {
                return None;
            }
            Some(index)
        };
        Some(Self {
            name,
            muted,
            volume,
            on,
            channel,
            battery,
            power,
            headphones,
            presets,
            media_index,
            no_transmit: s.no_transmit,
            tail,
        })
    }
    pub(in crate::server::inventory) fn rewrite(&self, group: &mut [u8]) -> Option<()> {
        let start = group.len().checked_sub(self.tail)?;
        *group.get_mut(start.checked_sub(5)?)? = u8::from(self.muted);
        let v = group.get_mut(start..)?.get_mut(..34)?;
        v[..4].copy_from_slice(&self.volume.to_be_bytes());
        v[7] = u8::from(self.on);
        v[8..12].copy_from_slice(&self.channel.to_be_bytes());
        v[21] = u8::from(self.battery);
        v[22..26].copy_from_slice(&self.power.to_be_bytes());
        v[30..34].copy_from_slice(&self.headphones.to_be_bytes());
        Some(())
    }

    pub(in crate::server::inventory) fn write_disc(
        &self,
        group: &mut Vec<u8>,
        index: Option<i16>,
    ) -> Option<()> {
        let start = group.len().checked_sub(if self.media_index.is_some() {
            7 + b"Base.Disc_Retail".len()
        } else {
            5
        })?;
        group.truncate(start);
        group.extend(index.unwrap_or(-1).to_be_bytes());
        group.extend([0, u8::from(index.is_some())]);
        if index.is_some() {
            stock::utf(group, b"Base.Disc_Retail");
        }
        group.push(u8::from(self.no_transmit));
        let len = u32::try_from(group.len().checked_sub(8)?).ok()?;
        group.get_mut(4..8)?.copy_from_slice(&len.to_be_bytes());
        Some(())
    }

    // The device section stores maxPresets before the packet's count and
    // rows. Its media trailer is variable length and must survive the edit.
    pub(in crate::server::inventory) fn write_presets(
        &self,
        group: &mut Vec<u8>,
        rows: &[u8],
    ) -> Option<()> {
        let start = group.len().checked_sub(self.tail)?.checked_add(34)?;
        let end = group.len().checked_sub(if self.media_index.is_some() {
            7 + b"Base.Disc_Retail".len()
        } else {
            5
        })?;
        group.get(start..end)?;
        group.splice(
            start..end,
            [1, 0, 0, 0, 10].into_iter().chain(rows.iter().copied()),
        );
        let len = group.len().checked_sub(8)?;
        if len > 512 {
            return None;
        }
        group
            .get_mut(4..8)?
            .copy_from_slice(&(len as u32).to_be_bytes());
        Some(())
    }
}
