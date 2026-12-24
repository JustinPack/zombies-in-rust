//! v251 IsoChunk.saveObjectState directory. This is separate from the raw
//! terrain: the key is z/y/x then object index, not the raw column order.
use std::io;

pub(super) const DOOR: u32 = 0x0020_97ce;
pub(super) const WINDOW: u32 = 0x9a70_c810;
const RADIO: u32 = 0x04b1_23db;
const TELEVISION: u32 = 0x2846_9432;
const MAX_OBJECTS: usize = 4096;

#[derive(Debug)]
pub(super) struct Entry {
    pub key: (u16, u16),
    pub hash: u32,
    pub offset: u32,
}

pub(super) fn index(state: &[u8]) -> io::Result<Box<[Entry]>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid chunk object directory");
    if state.is_empty() {
        return Ok(Box::default());
    }
    let mut entries = Vec::new();
    let mut rest = state;
    while rest != [255, 255] {
        let (head, tail) = rest.split_at_checked(10).ok_or_else(invalid)?;
        let short = |i: usize| u16::from_be_bytes([head[i], head[i + 1]]);
        let key = (short(0), short(2));
        let hash = super::word(&head[4..]);
        let size = short(8);
        // Java reads signed shorts. Nonempty records appear in strict order;
        // gaps are expected (most objects have no separate state).
        if key.0 >= 32 * 64
            || key.1 > i16::MAX as u16
            || !(1..=i16::MAX as u16).contains(&size)
            || entries.len() == MAX_OBJECTS
            || entries.last().is_some_and(|e: &Entry| e.key >= key)
        {
            return Err(invalid());
        }
        let (payload, next) = tail
            .split_at_checked(usize::from(size))
            .ok_or_else(invalid)?;
        match hash {
            DOOR if size != 7 || payload[..3].iter().any(|&v| v > 1) => return Err(invalid()),
            WINDOW if !matches!(payload, [0 | 1]) => return Err(invalid()),
            _ => (), // Preserve opaque records, never grant mutation by hash.
        }
        entries.push(Entry {
            key,
            hash,
            offset: (state.len() - tail.len()) as u32,
        });
        rest = next;
    }
    if entries.is_empty() {
        return Err(invalid());
    }
    Ok(entries.into_boxed_slice())
}

// IsoWaveSignal state carries device presets without their capacity,
// followed by the switch, frequency and volume from the DeviceData body.
fn wave(mut data: &[u8], television: bool) -> Option<Vec<u8>> {
    use crate::server::stock::{int, text};
    data = data.strip_prefix(&[1])?;
    text(&mut data, 32767)?;
    let (device, rest) = data.split_at_checked(48)?;
    let volume = f32::from_be_bytes(device[14..18].try_into().ok()?);
    if !(0.0..=1.).contains(&volume) || device[19] != u8::from(television) || device[21] > 1 {
        return None;
    }
    let mut out = Vec::new();
    match rest.split_first()? {
        (&0, _) => out.extend(0u32.to_be_bytes()),
        (&1, mut b) => {
            let capacity = int(&mut b)?;
            let entries = b;
            let count = int(&mut b)?;
            if count > capacity || count > 4096 {
                return None;
            }
            for _ in 0..count {
                text(&mut b, 32767)?;
                int(&mut b)?;
            }
            out.extend_from_slice(&entries[..entries.len() - b.len()]);
        }
        _ => return None,
    }
    out.extend_from_slice(&device[21..26]);
    out.extend_from_slice(&device[14..18]);
    Some(out)
}

/// Native equivalents of IsoChunk.saveObjectState and the recognized
/// static objects' saveState methods. Directory order is z/y/x/slot,
/// unlike raw columns. The upper level is exclusive even in a flat chunk.
pub(super) fn generate(raw: &[u8], dir: &super::raw::Directory) -> io::Result<Box<[u8]>> {
    let max = dir.maximum_level;
    let mut bytes = Vec::new();
    for o in &dir.objects {
        if o.square < 0 || i32::from(o.square) >= max * 64 || !matches!(o.class, 9 | 10 | 17 | 26) {
            continue;
        }
        let b = &raw[o.payload..];
        if matches!(o.class, 9 | 10) && b[0] == 0 {
            continue;
        }
        bytes.extend(o.square.to_be_bytes());
        bytes.extend(u16::from(o.slot).to_be_bytes());
        if matches!(o.class, 9 | 10) {
            let state = wave(b, o.class == 10)
                .ok_or_else(|| io::Error::other("unsupported saved device state"))?;
            let size = i16::try_from(state.len())
                .map_err(|_| io::Error::other("oversized saved device state"))?;
            bytes.extend((if o.class == 9 { RADIO } else { TELEVISION }).to_be_bytes());
            bytes.extend(size.to_be_bytes());
            bytes.extend(state);
        } else if o.class == 17 {
            bytes.extend(DOOR.to_be_bytes());
            bytes.extend(7u16.to_be_bytes());
            bytes.extend([b[0], b[1], b[23]]);
            bytes.extend(&b[19..23]);
        } else {
            bytes.extend(WINDOW.to_be_bytes());
            bytes.extend(1u16.to_be_bytes());
            bytes.push(b[6]);
        }
    }
    if !bytes.is_empty() {
        bytes.extend([255; 2]);
    }
    if bytes.len() > crate::chunk_record::MAX_STATE_LEN as usize {
        return Err(io::Error::other("oversized generated object state"));
    }
    Ok(bytes.into_boxed_slice())
}

/// Separate state is sparse (notably it skips negative and top floors).
/// Bind every recognized entry to the actual serialized slot, not the
/// converse. A door's key ID may be assigned during saveState, after Save.
pub(super) fn bind(
    entries: &[Entry],
    state: &[u8],
    raw: &[u8],
    dir: &super::raw::Directory,
) -> io::Result<()> {
    let invalid = || io::Error::other("state does not match serialized object");
    for entry in entries {
        let class = match entry.hash {
            DOOR => 17,
            WINDOW => 26,
            RADIO => 9,
            TELEVISION => 10,
            _ => continue,
        };
        let obj = dir
            .get(entry.key.0 as i16, entry.key.1)
            .filter(|o| o.class == class)
            .ok_or_else(invalid)?;
        let p = obj.payload;
        let at = entry.offset as usize;
        if (class == 17 && state[at..at + 3] != [raw[p], raw[p + 1], raw[p + 23]])
            || (class == 26 && state[at] != raw[p + 6])
        {
            return Err(invalid());
        }
    }
    Ok(())
}
