//! V251 saves the bulb's full type separately from the primary light RGB.
//! The nine stock normal-item tints are distinct. Preserve that identity
//! across consumption, lamp publication, failure and pristine reissue.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::server) struct Tint(&'static str, u32);

const COLORS: [Tint; 9] = [
    Tint("Blue", 0x0000ff),
    Tint("Cyan", 0x00ffff),
    Tint("Green", 0x00ff00),
    Tint("Magenta", 0xff00ff),
    Tint("Orange", 0xff8000),
    Tint("Pink", 0xff1493),
    Tint("Purple", 0x8000ff),
    Tint("Red", 0xff0000),
    Tint("Yellow", 0xffff00),
];

impl Tint {
    pub(in crate::server) fn named(name: &str) -> Option<Self> {
        let suffix = name.strip_prefix("LightBulb")?;
        COLORS.into_iter().find(|t| t.0 == suffix)
    }

    pub(in crate::server) fn rgb(self) -> i64 {
        i64::from(self.1)
    }

    pub(in crate::server) fn channels(self) -> [u8; 3] {
        let [_, r, g, b] = self.1.to_be_bytes();
        [r, g, b]
    }

    pub(super) fn settings(self, original: &[u8; 41]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(original.len() + self.0.len());
        bytes.extend(&original[..5]);
        bytes.extend(((14 + self.0.len()) as u16).to_be_bytes());
        bytes.extend(&original[7..21]);
        bytes.extend(self.0.as_bytes());
        bytes.extend(&original[21..]);
        bytes
    }
}

impl Lamp {
    pub(super) fn color_fits(&self, map: &Map, tint: Option<Tint>) -> bool {
        tint.is_none_or(|t| {
            map.power_fits(
                (self.xy.0 / 8, self.xy.1 / 8),
                self.key,
                self.at..self.at + self.settings.len(),
                self.settings.len() + t.0.len(),
            )
        })
    }

    // Installation links never change fixture. The low word of the
    // receipt transitions once from 0 to a new creation ID or -1 (failed).
    pub(super) fn bulb_link(&self, successor: i32) -> i64 {
        i64::from(self.key.unsigned_abs()) << 32 | i64::from(successor as u32)
    }

    pub(super) fn colored_source(&self, c: &Controls) -> io::Result<i32> {
        let id = c.get(self.socket(114)).ok_or_else(invalid)?;
        let id = i32::try_from(id).map_err(|_| invalid())?;
        if id <= 0 || c.get(Control(113, id, 0)) != Some(self.bulb_link(0)) {
            return Err(invalid());
        }
        Ok(id)
    }
}

impl Lamps {
    pub(super) fn restore_colors(&mut self, c: &Controls, broken: i64) -> io::Result<()> {
        let mut changes = BTreeMap::<i32, (i64, i32)>::new();
        let mut failures = 0;
        for (k @ Control(kind, id, slot), v) in c.entries() {
            if kind != 113 || slot != 0 {
                continue;
            }
            let key = -(v >> 32);
            let key = i32::try_from(key).map_err(|_| invalid())?;
            let next = v as i32;
            if key >= 0 || id <= 0 || next < -1 || c.revision(k) != 1 + i64::from(next != 0) {
                return Err(invalid());
            }
            let (count, installed) = changes.entry(key).or_default();
            *count += c.revision(k);
            if next == 0 {
                if *installed != 0 {
                    return Err(invalid());
                }
                *installed = id;
            }
            failures += i64::from(next == -1);
        }
        for l in self.sites.values_mut() {
            let socket = l.socket(114);
            let Some((count, installed)) = changes.remove(&l.key) else {
                if c.get(socket).is_some() {
                    return Err(invalid());
                }
                continue;
            };
            if c.revision(socket) != count
                || c.revision(l.socket(19)) <= count
                || c.get(socket) != Some(i64::from(installed))
            {
                return Err(invalid());
            }
            if installed != 0 {
                let rgb = l.bulb.ok_or_else(invalid)?;
                l.tint = Some(
                    COLORS
                        .into_iter()
                        .find(|t| t.rgb() == rgb)
                        .ok_or_else(invalid)?,
                );
            }
        }
        if !changes.is_empty() || failures > broken {
            return Err(invalid());
        }
        Ok(())
    }
}
