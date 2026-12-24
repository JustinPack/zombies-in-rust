//! The character's global level curve is independent of per-skill XP.
//! A v251 load corrects a total strictly above the following threshold.
//! Keep the input header as evidence until a normal XP operation saves it.
use super::*;

pub(in crate::server) const LEVEL_COUNT: i32 = 32;
pub(in crate::server) const MULTIPLIER: f32 = 2.5;

pub(in crate::server) fn base_points(level: i32) -> Option<i32> {
    Some(match level {
        ..0 => return None,
        0 => 25,
        1..=4 => 75 * level,
        5..=11 => 100 * (level - 1),
        12..=26 => 200 * (level - 6),
        _ => 4000 + 400 * (level.min(LEVEL_COUNT - 1) - 26),
    })
}

pub(in crate::server) fn required_xp(level: i32) -> Option<i32> {
    scaled_requirement(level, MULTIPLIER)
}

pub(in crate::server) fn scaled_requirement(level: i32, scale: f32) -> Option<i32> {
    let base = base_points(level)?;
    let extra = (level - (LEVEL_COUNT - 1)).max(0).checked_mul(400)?;
    Some((base.checked_add(extra)? as f32 * scale) as i32)
}

impl Progress {
    pub(super) fn globals(&self) -> Option<(f32, i32, i32)> {
        let mut global = self.header.get(self.header.len().checked_sub(12)?..)?;
        let mut total = float(&mut global)?;
        let level = stock::int(&mut global)? as i32;
        let previous = stock::int(&mut global)? as i32;
        // Preserve unsupported signed levels and overflowing extension
        // values verbatim. They cannot grant an individual perk.
        if let Some(current) = required_xp(level)
            && let Some(next) = level.checked_add(1).and_then(required_xp)
            && total > next as f32
        {
            total = current as f32;
        }
        Some((total, level, previous))
    }

    pub(in crate::server::survival) fn project_global(&self, xp: &mut [u8]) {
        if let Some((total, _, _)) = self.globals() {
            let at = self.header.len() - 12;
            xp[at..at + 4].copy_from_slice(&total.to_be_bytes());
        }
    }
}
