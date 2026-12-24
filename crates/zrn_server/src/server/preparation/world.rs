//! Build PZDATA06 from a pinned description of a fresh world. The client
//! registry must match the server's v251 pin.
use super::{fail, fresh_hex, media, options, publish_new, read_source, sha256, symbols};
use crate::prepared_terrain::PREPARED_SPAWN;
use crate::server::{
    inventory::Definitions,
    starter,
    stock::{Assets, MAX_ASSETS, utf},
    terrain::Audit,
};
use ring::rand::{SecureRandom, SystemRandom};
use std::collections::{BTreeMap, BTreeSet};
use std::{io, path::Path};

struct Source<'a> {
    checksums: [[u8; 32]; 3],
    wild: [&'a str; 2],
    sandbox: options::Sandbox,
    media: Vec<&'a str>,
    media_index: Option<[u8; 32]>,
    shared_map: Option<[u8; 32]>,
    channels: BTreeMap<&'a str, Vec<(i32, &'a str)>>,
}

fn invalid() -> io::Error {
    fail("invalid world.txt for PZ-WORLD-251.1")
}

fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.trim() == s && !s.chars().any(char::is_control)
}

fn content_hash(line: Option<&str>, key: &str) -> io::Result<[u8; 32]> {
    let value = line.and_then(|l| l.strip_prefix(key)).ok_or_else(invalid)?;
    if !value
        .bytes()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || value.bytes().all(|c| c == b'0')
    {
        return Err(invalid());
    }
    value.as_bytes().try_into().map_err(|_| invalid())
}

impl<'a> Source<'a> {
    fn parse(text: &'a str) -> io::Result<Self> {
        let mut lines = text.lines();
        if lines.next() != Some("PZ-WORLD-251.1") {
            return Err(invalid());
        }
        let checksums = [
            content_hash(lines.next(), "lua\t")?,
            content_hash(lines.next(), "scripts\t")?,
            content_hash(lines.next(), "animations\t")?,
        ];
        let berry = lines
            .next()
            .and_then(|l| l.strip_prefix("berry\t"))
            .ok_or_else(invalid)?;
        let mushroom = lines
            .next()
            .and_then(|l| l.strip_prefix("mushroom\t"))
            .ok_or_else(invalid)?;
        if !matches!(
            berry.strip_prefix("Base.BerryGeneric").map(str::as_bytes),
            Some([b'1'..=b'5'])
        ) || !matches!(
            mushroom
                .strip_prefix("Base.MushroomGeneric")
                .map(str::as_bytes),
            Some([b'1'..=b'6'])
        ) {
            return Err(invalid());
        }
        let mut requested = BTreeMap::new();
        let mut media = Vec::new();
        let mut media_index = None;
        let mut shared_map = None;
        let mut ids = BTreeSet::new();
        let mut channels = BTreeMap::<_, Vec<_>>::new();
        let mut frequencies = BTreeSet::new();
        for line in lines {
            let mut cols = line.split('\t');
            match (
                cols.next(),
                cols.next(),
                cols.next(),
                cols.next(),
                cols.next(),
            ) {
                (Some("option"), Some(name), Some(value), None, None)
                    if label(name, 64) && label(value, 32) && requested.len() < 128 =>
                {
                    if requested.insert(name, value).is_some() {
                        return Err(invalid());
                    }
                }
                (Some("media"), Some(id), None, None, None)
                    if media_index.is_none()
                        && label(id, 512)
                        && media.len() < 32767
                        && ids.insert(id) =>
                {
                    media.push(id);
                }
                (Some("media-index"), Some(hash), None, None, None)
                    if media.is_empty() && media_index.is_none() =>
                {
                    media_index = Some(media::pin(hash)?);
                }
                (Some("shared-map"), Some(hash), None, None, None) if shared_map.is_none() => {
                    shared_map = Some(media::pin(hash)?);
                }
                (Some("station"), Some(group), Some(frequency), Some(name), None)
                    if label(group, 64) && label(name, 128) && frequencies.len() < 4096 =>
                {
                    let frequency = frequency
                        .parse::<i32>()
                        .ok()
                        .filter(|&n| n > 0)
                        .ok_or_else(invalid)?;
                    if !frequencies.insert(frequency) {
                        return Err(invalid());
                    }
                    channels.entry(group).or_default().push((frequency, name));
                }
                _ => return Err(invalid()),
            }
        }
        if (media.is_empty() && media_index.is_none()) || !(1..=256).contains(&channels.len()) {
            return Err(invalid());
        }
        Ok(Self {
            checksums,
            wild: [berry, mushroom],
            sandbox: options::compile(requested)?,
            media,
            media_index,
            shared_map,
            channels,
        })
    }

    fn recorded_media(&self, dir: &Path) -> io::Result<Vec<u8>> {
        if let Some(pin) = self.media_index {
            return media::load_index(dir, pin);
        }
        let mut out = (self.media.len() as u32).to_be_bytes().to_vec();
        for id in &self.media {
            utf(&mut out, id.as_bytes());
        }
        Ok(out)
    }

    fn radio(&self) -> Vec<u8> {
        let mut out = (self.channels.len() as u32).to_be_bytes().to_vec();
        for (category, channels) in &self.channels {
            utf(&mut out, category.as_bytes());
            out.extend((channels.len() as u32).to_be_bytes());
            for (frequency, name) in channels {
                out.extend(frequency.to_be_bytes());
                utf(&mut out, name.as_bytes());
            }
        }
        out.push(u8::from(self.sandbox.post_silence));
        out
    }
}

fn draw(rng: &SystemRandom, bound: u32) -> io::Result<u32> {
    loop {
        let mut bytes = [0; 4];
        rng.fill(&mut bytes)
            .map_err(|_| fail("random source unavailable"))?;
        let n = u32::from_be_bytes(bytes);
        if n >= bound.wrapping_neg() % bound {
            return Ok(n % bound);
        }
    }
}

fn user_role() -> Vec<u8> {
    let mut out = Vec::new();
    utf(&mut out, b"user");
    utf(&mut out, b"Have no capabilities.");
    for n in [0.9f32, 0.9, 0.9, 1.] {
        out.extend(n.to_be_bytes());
    }
    out.extend(2000i32.to_be_bytes());
    out.extend([1, 1, 1]); // one capability, LoginOnServer ordinal, read-only
    out
}

// Kahlua primitive values for the fixed spawn and fresh system tables.
fn text(out: &mut Vec<u8>, value: &[u8]) {
    out.push(0);
    utf(out, value);
}
fn number(out: &mut Vec<u8>, value: i32) {
    out.push(1);
    out.extend(f64::from(value).to_be_bytes());
}
fn table(out: &mut Vec<u8>, count: u32) {
    out.push(2);
    out.extend(count.to_be_bytes());
}

fn region(spawn: [i32; 3]) -> Vec<u8> {
    let mut out = 2u32.to_be_bytes().to_vec();
    text(&mut out, b"name");
    text(&mut out, b"Muldraugh, KY");
    text(&mut out, b"points");
    table(&mut out, 1);
    text(&mut out, b"unemployed"); // stock fallback for every profession
    table(&mut out, 1);
    number(&mut out, 1);
    table(&mut out, 3);
    for (name, value) in [b"posX", b"posY", b"posZ"].into_iter().zip(spawn) {
        text(&mut out, name);
        number(&mut out, value);
    }
    out
}

fn globals() -> Vec<u8> {
    let systems = ["campfire", "farming", "feedingTrough", "rainbarrel", "trap"];
    let mut out = vec![systems.len() as u8];
    for name in systems {
        utf(&mut out, name.as_bytes());
        out.push(1);
        out.extend((1u32 + u32::from(name == "farming")).to_be_bytes());
        text(&mut out, b"_objects");
        table(&mut out, 0);
        if name == "farming" {
            text(&mut out, b"hoursElapsed");
            number(&mut out, 0);
        }
    }
    out
}

fn outfits(rng: &SystemRandom) -> io::Result<Vec<u8>> {
    let mut out = b"PSTZ".to_vec();
    out.extend(1u32.to_be_bytes());
    out.extend(500u16.to_be_bytes());
    for _ in 0..500 {
        out.extend(u64::from(draw(rng, i32::MAX as u32)?).to_be_bytes());
    }
    Ok(out)
}

fn fishing(rng: &SystemRandom) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    for n in [draw(rng, 100000)?, draw(rng, 100000)?, 0, 0] {
        out.extend(n.to_be_bytes());
    }
    Ok(out)
}

fn dictionary(mut raw: Vec<u8>) -> Vec<u8> {
    utf(&mut raw, b"DICTIONARY_PACKET_END");
    let mut packet = (raw.len() as u32).to_be_bytes().to_vec();
    packet.extend(raw);
    packet
}

fn block(out: &mut Vec<u8>, data: &[u8]) -> io::Result<()> {
    if data.is_empty() || out.len() + data.len() + 4 > MAX_ASSETS {
        return Err(fail("world data exceeds PZDATA06 size limit"));
    }
    out.extend((data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    Ok(())
}

fn compile(
    dir: &Path,
    source: Source<'_>,
    manifest: [u8; 32],
    raw: Vec<u8>,
) -> io::Result<Vec<u8>> {
    let rng = SystemRandom::new();
    let reset = draw(&rng, 1_000_000_000)?;
    let (x, y, z) = PREPARED_SPAWN;
    let spawn = [x, y, z];
    let mut out = b"PZDATA06".to_vec();
    out.extend(fresh_hex()?);
    out.extend(manifest);
    for checksum in source.checksums {
        out.extend(checksum);
    }
    out.extend(reset.to_be_bytes());
    for coordinate in spawn {
        out.extend(coordinate.to_be_bytes());
    }
    block(&mut out, &user_role())?;
    block(&mut out, &options::public_options(reset, spawn))?;
    block(&mut out, &source.sandbox.packet)?;
    block(&mut out, &source.sandbox.time)?;
    block(&mut out, &source.sandbox.erosion)?;
    block(&mut out, &globals())?;
    let mut wild = Vec::new();
    for name in source.wild {
        utf(&mut wild, name.as_bytes());
    }
    block(&mut out, &wild)?;
    block(&mut out, &dictionary(raw))?;
    out.extend(1u32.to_be_bytes());
    block(&mut out, &region(spawn))?;
    block(&mut out, &outfits(&rng)?)?;
    block(&mut out, &[0; 2])?; // zero player zombie descriptors
    block(&mut out, &source.recorded_media(dir)?)?;
    block(&mut out, &symbols::shared_map(dir, source.shared_map)?)?;
    block(&mut out, &[0; 8])?; // no visited map for a fresh account
    block(&mut out, &fishing(&rng)?)?;
    let channels = source.radio();
    if channels.len() > 60_000 {
        return Err(fail("radio channel table exceeds single packet limit"));
    }
    block(&mut out, &channels)?;
    Ok(out)
}

/// Build the world component only. Its fresh identity must be used by the
/// later starter and terrain writers. The expected manifest pin is external.
pub fn prepare_world(source: &Path, manifest: [u8; 32], dir: &Path) -> io::Result<[u8; 32]> {
    for name in [
        "stock-world.data",
        "stock-starter.data",
        "stock-terrain.data",
    ] {
        if dir.join(name).try_exists()? {
            return Err(fail(
                "prepare-world requires a directory without pack components",
            ));
        }
    }
    let description = read_source(&source.join("world.txt"), 512 << 10)?;
    if sha256(&description) != manifest {
        return Err(fail("world.txt SHA-256 mismatch"));
    }
    let config = Source::parse(std::str::from_utf8(&description).map_err(|_| invalid())?)?;
    let raw = read_source(&source.join("WorldDictionary.bin"), MAX_ASSETS)?;
    let pack = compile(source, config, manifest, raw)?;
    let assets = Assets::decode(&pack).ok_or_else(invalid)?;
    // Require the exact known packet image. Do not trust a matching item
    // prefix with an unrecognized script, entity or object dictionary tail.
    assets.verify_key_dictionary(Audit::Expanded)?;
    Definitions::check_world_output(dir, &assets)?;
    assets.survival_rules()?;
    assets.climate_rules()?;
    assets.xp_rates()?;
    starter::assemble_starter(&assets, &sha256(&pack))?;
    publish_new(&dir.join("stock-world.data"), &pack)
}
