//! Optional stock recording catalog. The declaration digest authenticates
//! categories and rarity. The world's lobby table alone supplies wire IDs.
use super::*;
use crate::server::preparation::{media, read_source, sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::server) struct Recording {
    pub index: i16,
    pub id: String,
    pub media_type: i8,
    pub tier: u8,
    pub labels: [Option<String>; 4],
    pub lines: std::sync::Arc<[media::MediaLine]>,
    pub category: &'static str,
    pub display_key: String,
}

#[derive(Default)]
pub(super) struct Recordings {
    entries: Vec<Recording>,
    retail: [[Vec<i16>; 3]; 2],
    home: Vec<i16>,
    history: Option<History>,
    timings: Option<Timings>,
}

struct Timings {
    digest: [u8; 32],
    lengths: BTreeMap<i16, Vec<(u16, String)>>,
}

// The server needs String.length() in the server locale for timing, never
// localized content or an interval supplied by the player. Keep each row
// keyed by the stable declaration ID until the lobby index is known.
impl Timings {
    fn read_lengths(path: &Path, discs: &BTreeMap<&str, (i16, Vec<&str>)>) -> io::Result<Self> {
        let source = read_source(path, 16 << 10)?;
        let mut lines = std::str::from_utf8(&source)
            .map_err(|_| mismatch())?
            .lines();
        if lines.next() != Some("PZ-RECORDING-LENGTHS-251.1") || discs.len() != 69 {
            return Err(mismatch());
        }
        let mut lengths = BTreeMap::new();
        for row in lines {
            let (id, body) = row.split_once('\t').ok_or_else(mismatch)?;
            let (index, guids) = discs.get(id).ok_or_else(mismatch)?;
            let mut clip = Vec::with_capacity(guids.len());
            for part in body.split(',') {
                let n: u16 = part.parse().map_err(|_| mismatch())?;
                if n == 0 || n.to_string() != part {
                    return Err(mismatch());
                }
                let &guid = guids.get(clip.len()).ok_or_else(mismatch)?;
                clip.push((n, guid.to_owned()));
            }
            if clip.len() != guids.len() || lengths.insert(*index, clip).is_some() {
                return Err(mismatch());
            }
        }
        if lengths.len() != discs.len() {
            return Err(mismatch());
        }
        Ok(Self {
            digest: sha256(&source),
            lengths,
        })
    }
}

struct History {
    digest: [u8; 32],
    version: u32,
    used: BTreeSet<i16>,
}

fn mismatch() -> io::Error {
    io::Error::other("stock-loot recording IDs or categories do not match the world")
}

impl Recordings {
    pub(super) fn load(dir: &Path, assets: &crate::server::Assets) -> io::Result<Option<Self>> {
        let dir = dir.join("stock-loot");
        let path = dir.join("recorded_media.lua");
        let history = dir.join("recorded_media.bin");
        let timings = dir.join("recording-lengths.txt");
        if !path.try_exists()? {
            if history.try_exists()? || timings.try_exists()? {
                return Err(mismatch());
            }
            return Ok(None);
        }
        let source = read_source(&path, 1 << 20)?;
        let mut declarations = media::declarations(&source)?;
        let mut packet = assets.recorded_media();
        let count = declarations.len();
        if stock::int(&mut packet) != Some(count as u32) {
            return Err(mismatch());
        }
        let mut result = Self::default();
        let mut discs = BTreeMap::new();
        for n in 0..count {
            let id = stock::text(&mut packet, 36)
                .and_then(|b| std::str::from_utf8(b).ok())
                .ok_or_else(mismatch)?;
            let clip = declarations.remove(id).ok_or_else(mismatch)?;
            let index = i16::try_from(n).map_err(|_| mismatch())?;
            let category = clip.category;
            let media_type = i8::from(category != "CDs");
            if media_type == 0 {
                discs.insert(id, (index, clip.disc_lines));
            }
            if category != "Home-VHS" {
                result.retail[media_type as usize][clip.tier].push(index);
            } else {
                result.home.push(index);
            }
            result.entries.push(Recording {
                index,
                id: id.to_owned(),
                media_type,
                tier: clip.tier as u8,
                labels: clip.labels.map(|key| key.map(str::to_owned)),
                lines: clip.lines.into(),
                category,
                display_key: clip.display.to_owned(),
            });
        }
        if !packet.is_empty()
            || !declarations.is_empty()
            || result.home.is_empty()
            || result.retail.iter().any(|tiers| tiers[0].is_empty())
        {
            return Err(mismatch());
        }
        if history.try_exists()? {
            result.read_history(&history, assets.recorded_media())?;
        }
        if timings.try_exists()? {
            result.timings = Some(Timings::read_lengths(&timings, &discs)?);
        }
        Ok(Some(result))
    }

    // An old offline save kept a world-wide list of heard lines.
    // A dedicated server has no local player to inherit it. Consume
    // the entire section before looking for the home-tape indexes.
    fn take_legacy_lines(&self, bytes: &mut &[u8]) -> io::Result<()> {
        let count = stock::int(bytes).ok_or_else(mismatch)? as usize;
        let mut known: BTreeSet<&str> = self.entries.iter()
            .flat_map(|entry| entry.lines.iter().map(|line| line.guid.as_str()))
            .collect();
        if count > known.len() {
            return Err(mismatch());
        }
        for _ in 0..count {
            let guid = stock::text(bytes, 39)
                .and_then(|raw| std::str::from_utf8(raw).ok())
                .ok_or_else(mismatch)?;
            if !known.remove(guid) {
                return Err(mismatch());
            }
        }
        Ok(())
    }

    // Both save versions must use the world's exact lobby order.
    // A missing history file is not evidence that no home tapes exist.
    fn read_history(&mut self, path: &Path, lobby: &[u8]) -> io::Result<()> {
        let source = read_source(path, 1 << 20)?;
        let mut b = source.as_slice();
        let version = stock::int(&mut b).ok_or_else(mismatch)?;
        b = b.strip_prefix(lobby).ok_or_else(mismatch)?;
        match version {
            1 => self.take_legacy_lines(&mut b)?,
            2 if source.len() <= 32 << 10 => (),
            _ => return Err(mismatch()),
        }
        let count = stock::int(&mut b).ok_or_else(mismatch)? as usize;
        if count > self.home.len() || b.len() != 2 * count {
            return Err(mismatch());
        }
        let mut used = BTreeSet::new();
        for pair in b.chunks_exact(2) {
            let index = i16::from_be_bytes([pair[0], pair[1]]);
            if !self.home.contains(&index) || !used.insert(index) {
                return Err(mismatch());
            }
        }
        self.history = Some(History {
            digest: sha256(&source),
            version,
            used,
        });
        Ok(())
    }

    pub(super) fn bind_recording_source(&self, h: &mut Context) {
        h.update(b"stock-loot-recorded-v1");
        h.update(media::MEDIA_SOURCE.as_bytes());
        if let Some(history) = &self.history {
            h.update(if history.version == 1 { b"stock-loot-home-v1" } else { b"stock-loot-home-v2" });
            h.update(&history.digest);
        }
        if let Some(timings) = &self.timings {
            h.update(b"stock-loot-disc-lengths-v1");
            h.update(&timings.digest);
        }
    }

    pub(super) fn lookup(&self, d: &Definition, index: i16) -> Option<&Recording> {
        let clip = self.entries.get(usize::try_from(index).ok()?)?;
        (d.media_category.as_deref() == Some(clip.category)).then_some(clip)
    }
}

impl Definition {
    pub(in crate::server::inventory) fn home_video(&self) -> bool {
        self.family == "normal"
            && self.name == "VHS_Home"
            && self.media_category.as_deref() == Some("Home-VHS")
            && self.category == "Entertainment"
            && self.weight == 500
    }

    fn retail_type(&self) -> Option<usize> {
        if self.family != "normal" || self.category != "Entertainment" {
            return None;
        }
        match (
            self.name.as_str(),
            self.media_category.as_deref(),
            self.weight,
        ) {
            ("Disc_Retail", Some("CDs"), 300) => Some(0),
            ("VHS_Retail", Some("Retail-VHS"), 500) => Some(1),
            _ => None,
        }
    }
}

impl Definitions {
    pub(in crate::server::inventory) fn recording_schedule(
        &self,
        index: i16,
    ) -> Option<&[(u16, String)]> {
        Some(
            self.recordings
                .as_ref()?
                .timings
                .as_ref()?
                .lengths
                .get(&index)?
                .as_slice(),
        )
    }

    pub(in crate::server) fn media_entries(&self) -> &[Recording] {
        self.recordings
            .as_ref()
            .map_or(&[], |table| table.entries.as_slice())
    }

    pub(in crate::server) fn bind_recordings(
        &mut self,
        dir: &Path,
        assets: &crate::server::Assets,
    ) -> io::Result<()> {
        if let Some(table) = Recordings::load(dir, assets)? {
            for name in ["Base.Disc_Retail", "Base.VHS_Retail"] {
                let (_, d) = self.loot_item(name).ok_or_else(mismatch)?;
                if d.retail_type().is_none() || d.simple || d.fluid.is_some() {
                    return Err(mismatch());
                }
            }
            if table.history.is_some() {
                let (_, home) = self.loot_item("Base.VHS_Home").ok_or_else(mismatch)?;
                let (_, replacement) = self.loot_item("Base.VHS_Retail").ok_or_else(mismatch)?;
                if !home.home_video()
                    || home.simple
                    || home.fluid.is_some()
                    || home.maximum != replacement.maximum
                    || home.weight != replacement.weight
                {
                    return Err(mismatch());
                }
            }
            self.recordings = Some(table);
        }
        Ok(())
    }

    pub(in crate::server::inventory) fn retail_media(&self, d: &Definition) -> bool {
        self.recordings.is_some() && d.retail_type().is_some()
    }

    pub(in crate::server::inventory) fn home_history(&self) -> Option<&BTreeSet<i16>> {
        Some(&self.recordings.as_ref()?.history.as_ref()?.used)
    }

    pub(in crate::server::inventory) fn home_index(&self, index: i16) -> bool {
        self.recordings
            .as_ref()
            .is_some_and(|r| r.home.contains(&index))
    }

    pub(in crate::server::inventory) fn draw_home(
        &self,
        rng: &mut loot::Random,
    ) -> io::Result<Option<i16>> {
        let table = self.recordings.as_ref().ok_or_else(mismatch)?;
        if table.history.is_none() {
            return Err(mismatch());
        }
        if rng.below(1000)? >= 200 {
            return Ok(None);
        }
        let choice = rng.below(table.home.len() as u32)? as usize;
        Ok(Some(table.home[choice]))
    }

    pub(in crate::server::inventory) fn draw_recording(
        &self,
        d: &Definition,
        rng: &mut loot::Random,
    ) -> io::Result<i16> {
        let kind = d.retail_type().ok_or_else(mismatch)?;
        let tiers = &self.recordings.as_ref().ok_or_else(mismatch)?.retail[kind];
        let tier = match rng.below(1000)? {
            0..100 => 2,
            100..400 => 1,
            _ => 0,
        };
        let choices = if tiers[tier].is_empty() {
            &tiers[0]
        } else {
            &tiers[tier]
        };
        Ok(choices[rng.below(choices.len() as u32)? as usize])
    }

    // ItemContainer.AddItems calls the ordinary factory, unlike a
    // picker roll which assigns a clip. A blank home cassette does
    // not draw from, or append to, the one-time recording history.
    pub(in crate::server::inventory) fn blank_media_data(
        &self,
        registry: u16,
        id: i32,
        condition: u8,
    ) -> Option<Vec<u8>> {
        if !self.stock_loot {
            return None;
        }
        let d = self.entries.get(&registry)?;
        if !d.home_video() {
            d.retail_type()?;
        }
        if id <= 0 || condition > d.maximum || d.hidden || d.fluid.is_some() {
            return None;
        }
        let mut data = registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        if condition == d.maximum {
            data.push(0x40);
        } else {
            data.extend([0x44, condition]);
        }
        data.extend(0x0200_2000u32.to_be_bytes());
        data.extend(0f32.to_be_bytes());
        Some(data)
    }

    pub(in crate::server::inventory) fn recording_data(
        &self,
        registry: u16,
        id: i32,
        condition: u8,
        index: i16,
    ) -> Option<Vec<u8>> {
        let d = self.entries.get(&registry)?;
        if !d.home_video() || self.home_history().is_none() {
            d.retail_type()?;
        }
        self.recordings.as_ref()?.lookup(d, index)?;
        if id <= 0 || condition != d.maximum {
            return None;
        }
        let mut data = registry.to_be_bytes().to_vec();
        data.push(255);
        data.extend(id.to_be_bytes());
        data.push(0x40);
        // Initialized, zero wet cooldown and the short recording index.
        // Loading the index sets the localized display name on each client.
        data.extend(0x0240_2000u32.to_be_bytes());
        data.extend(0f32.to_be_bytes());
        data.extend(index.to_be_bytes());
        Some(data)
    }
}
