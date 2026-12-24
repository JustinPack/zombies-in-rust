//! Stock recorded_media.bin version 2. Never execute recorded_media.lua.
//! Read IDs and selection metadata from an exact authenticated source and
//! preserve the supplied fresh registry's index order.
use super::{fail, read_source, sha256};
use crate::server::stock::{int, text, utf};
use std::{collections::BTreeMap, io, path::Path};

pub(in crate::server) const MEDIA_SOURCE: &str =
    "6cd4fa68f29ad880ab54ea45fd365fedaab50be6a08bee720e001fe247d0aae3";
const ENTRIES: u32 = 352;

fn invalid() -> io::Error {
    fail("invalid or mismatched fresh recorded media source")
}

pub(super) fn pin(s: &str) -> io::Result<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(std::array::from_fn(|i| {
        u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()
    }))
}

pub(in crate::server) struct Declaration<'a> {
    pub category: &'static str,
    pub display: &'a str,
    pub tier: usize,
    pub labels: [Option<&'a str>; 4],
    pub lines: Vec<MediaLine>,
    pub disc_lines: Vec<&'a str>,
}

pub(in crate::server) struct MediaLine {
    pub guid: String,
    pub codes: String,
    pub color: [f32; 3],
}

// The pinned table contains opaque localization keys, never the dialogue.
// Read the exact tuple consumed by the recorded-media registration callback.
fn media_line(line: &str) -> io::Result<(&str, MediaLine)> {
    let channel = |s: &str| {
        s.parse::<f32>()
            .ok()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(invalid)
    };
    let (guid, rest) = line
        .strip_prefix("{ text = \"")
        .and_then(|s| s.split_once("\", r = "))
        .ok_or_else(invalid)?;
    let (r, rest) = rest.split_once(", g = ").ok_or_else(invalid)?;
    let (g, rest) = rest.split_once(", b = ").ok_or_else(invalid)?;
    let (b, codes) = rest
        .strip_suffix("\" },")
        .and_then(|s| s.split_once(", codes = \""))
        .ok_or_else(invalid)?;
    if guid.len() != 39 || !guid.starts_with("RM_") || codes.is_empty() {
        return Err(invalid());
    }
    let mut color = [channel(r)?, channel(g)?, channel(b)?];
    if color == [0.; 3] {
        color = [1.; 3];
    }
    Ok((
        guid,
        MediaLine {
            guid: guid.to_owned(),
            codes: codes.to_owned(),
            color,
        },
    ))
}

pub(in crate::server) fn declarations(
    source: &[u8],
) -> io::Result<BTreeMap<&str, Declaration<'_>>> {
    if sha256(source) != pin(MEDIA_SOURCE)? {
        return Err(invalid());
    }
    let mut ids = BTreeMap::new();
    let source = std::str::from_utf8(source).map_err(|_| invalid())?;
    // Never load translations or treat supplied strings as executable Lua.
    for block in source.split("\nRecMedia[\"").skip(1) {
        let mut lines = block.lines();
        let id = lines
            .next()
            .and_then(|l| l.strip_suffix("\"] = {"))
            .ok_or_else(invalid)?;
        let (mut category, mut display, mut tier) = (None, None, None);
        let mut labels = [None; 4];
        let mut metadata = Vec::new();
        let mut disc_lines = Vec::new();
        for line in lines.map(str::trim) {
            if line.starts_with("{ text = ") {
                let (guid, data) = media_line(line)?;
                if data.codes == "BOR-1" {
                    disc_lines.push(guid);
                }
                metadata.push(data);
            } else if let Some(value) = line.strip_prefix("category = ") {
                category = Some(match value {
                    "\"CDs\"," => "CDs",
                    "\"Retail-VHS\"," => "Retail-VHS",
                    "\"Home-VHS\"," => "Home-VHS",
                    _ => return Err(invalid()),
                });
            } else if let Some(value) = line.strip_prefix("itemDisplayName = \"") {
                display = value.strip_suffix("\",");
            } else if let Some(value) = line.strip_prefix("spawning = ") {
                tier = Some(match value {
                    "0," => 0,
                    "1," => 1,
                    "2," => 2,
                    _ => return Err(invalid()),
                });
            } else if let Some((name, value)) = line.split_once(" = ")
                && let Some(index) = ["title", "subtitle", "author", "extra"]
                    .iter()
                    .position(|&k| k == name)
                && value != "nil,"
            {
                labels[index] = Some(
                    value
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix("\","))
                        .ok_or_else(invalid)?,
                );
            }
        }
        let category = category.ok_or_else(invalid)?;
        if category != "CDs" {
            disc_lines.clear();
        } else if metadata.is_empty() || disc_lines.len() != metadata.len() {
            return Err(invalid());
        }
        let item = Declaration {
            category,
            display: display.ok_or_else(invalid)?,
            tier: tier.ok_or_else(invalid)?,
            labels,
            lines: metadata,
            disc_lines,
        };
        if id.len() != 36 || ids.insert(id, item).is_some() {
            return Err(invalid());
        }
    }
    if ids.len() != ENTRIES as usize {
        return Err(invalid());
    }
    Ok(ids)
}

pub(super) fn load_index(dir: &Path, expected: [u8; 32]) -> io::Result<Vec<u8>> {
    let source = read_source(&dir.join("recorded_media.lua"), 1 << 20)?;
    let mut ids = declarations(&source)?;
    let index = read_source(&dir.join("recorded_media.bin"), 32 << 10)?;
    if sha256(&index) != expected {
        return Err(invalid());
    }
    let mut b = index.as_slice();
    if int(&mut b) != Some(2) || int(&mut b) != Some(ENTRIES) {
        return Err(invalid());
    }
    let mut packet = ENTRIES.to_be_bytes().to_vec();
    for _ in 0..ENTRIES {
        let id = text(&mut b, 36).ok_or_else(invalid)?;
        if ids
            .remove(std::str::from_utf8(id).map_err(|_| invalid())?)
            .is_none()
        {
            return Err(invalid());
        }
        utf(&mut packet, id);
    }
    if !ids.is_empty() || int(&mut b) != Some(0) || !b.is_empty() {
        return Err(invalid());
    }
    Ok(packet)
}
