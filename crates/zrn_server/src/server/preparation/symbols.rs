//! The lobby's WorldMap request contains a common image for all players.
//! Admit only an explicitly pinned public symbol catalog in a fresh pack.
use super::{fail, read_source, sha256};
use crate::server::{inventory::MapSymbol, stock};
use std::{collections::BTreeSet, io, path::Path};

const LIMIT: usize = 64 * 1024;

pub(super) fn shared_map(dir: &Path, pin: Option<[u8; 32]>) -> io::Result<Vec<u8>> {
    let Some(pin) = pin else {
        return Ok(vec![0; 5]);
    };
    let source = read_source(&dir.join("servermap_symbols.bin"), LIMIT + 12)?;
    if sha256(&source) != pin {
        return Err(fail("shared-map SHA-256 mismatch"));
    }
    request_body(&source).ok_or_else(|| fail("expected public v251 server map symbols"))
}

pub(in crate::server) fn map_name<'a>(b: &mut &'a [u8]) -> Option<&'a str> {
    let author = std::str::from_utf8(stock::text(b, 128)?).ok()?;
    if author.is_empty()
        || author.trim() != author
        || author.chars().any(|c| {
            c.is_control()
                || matches!(c, '<' | '>' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    Some(author)
}

fn public_author<'a>(b: &mut &'a [u8]) -> Option<&'a str> {
    let author = map_name(b)?;
    // Exactly the everyone bit. Faction, safehouse and named recipients
    // cannot be represented by this public-only import.
    *b = b.strip_prefix(&[1])?;
    Some(author)
}

fn request_body(source: &[u8]) -> Option<Vec<u8>> {
    let mut b = source.strip_prefix(b"WMSY")?;
    if stock::int(&mut b)? != 251 || stock::int(&mut b)? != 2 {
        return None;
    }
    let layers = MapSymbol::read_layers(&mut b)?;
    let count = stock::int(&mut b)?;
    // A network symbol needs at least eight bytes of author and ID data
    // and 34 bytes of v2 payload even for a one-character texture ID.
    if count as usize > b.len() / 42 {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut out = vec![layers.len() as u8];
    for layer in &layers {
        stock::utf(&mut out, layer.as_bytes());
    }
    out.extend(count.to_be_bytes());
    for next in 1..=count {
        let id = i32::try_from(stock::int(&mut b)?).ok()?;
        if id <= 0 || !ids.insert(id) {
            return None;
        }
        let author = public_author(&mut b)?;
        let symbol = MapSymbol::read_symbol(&mut b, &layers, false)?;
        if let Some(layer) = &symbol.layer {
            used.insert(layer.clone());
        }
        // Reload assigns fresh IDs in stream order even when the source
        // contains gaps from previously removed symbols.
        out.extend(next.to_be_bytes());
        stock::utf(&mut out, author.as_bytes());
        out.push(1);
        symbol.write_symbol(&mut out, &layers)?;
    }
    (b.is_empty() && out.len() <= LIMIT && used.len() == layers.len()).then_some(out)
}
