//! Export only decoded values. Part offsets stay private to this save.
use super::*;

pub(in crate::server) struct PartView<'a> {
    pub fields: Vec<(u8, f32)>,
    pub dressing: &'a str,
    pub splint: &'a str,
    pub injured: bool,
    pub pain: f32,
    pub scale: f32,
    pub dressing_need: f32,
}

pub(in crate::server) struct Symptoms {
    pub infection_start: f32,
    pub duration: f32,
    pub recovering: bool,
    pub apparent: f32,
    pub risk: f32,
    pub cold_reduction: f32,
    pub pain_reduction: f32,
    pub cold_damage: f32,
}

impl Part {
    // Divisors are keyed by BodyPartType, never loaded from the
    // network. Torso, neck and head have no limb speed modifiers.
    fn speed_divisors(index: usize) -> [f32; 4] {
        match index {
            0..=3 => [85., 95., 45., 60.],
            4 | 5 => [65., 75., 35., 40.],
            10..=14 => [45., 55., 15., 20.],
            15 | 16 => [35., 45., 10., 15.],
            _ => [0.; 4],
        }
    }

    fn fracture_penalty(&self, body: &[u8]) -> f32 {
        let duration = self.value(body, 28);
        let severity = if duration > 20. { 1. } else if duration > 10. { 0.7 } else { 0.4 };
        let support = self.value(body, 30);
        if support > 0. {
            (severity - 0.2 - (support / 10.).min(0.8)).max(0.)
        } else {
            severity
        }
    }

    fn limb_penalty(&self, body: &[u8], index: usize) -> f32 {
        if self.enabled(body, 31) {
            return 1.;
        }
        if self.value(body, 28) > 0. {
            return self.fracture_penalty(body);
        }
        let dressed = self.enabled(body, 2);
        let splint = self.enabled(body, 29);
        let stitched = self.value(body, 21) > 0.;
        let [scratch, cut, burn, deep, bite] = [13, 40, 32, 19, 14].map(|tag| self.value(body, tag));
        let mut penalty = 0.;
        if index >= 15 && (burn > 5. || stitched || bite > 0.
            || self.enabled(body, 9) || splint || self.enabled(body, 20))
        {
            penalty = if stitched { 0.7 } else { 1. };
            if dressed {
                penalty *= 0.7;
            }
        }
        if scratch > 2. || cut > 5. || burn > 0. || deep > 0. || splint || bite > 0. {
            let [s, c, b, w] = Self::speed_divisors(index);
            penalty += scratch / s + cut / c + burn / b + deep / w;
            penalty += bite / 20.;
            if dressed {
                penalty *= 0.5;
            }
        }
        penalty
    }

    fn dressing_need(&self, body: &[u8], scale: f32) -> f32 {
        Self::dressing_priority(
            |tag| self.value(body, tag),
            |tag| self.enabled(body, tag),
            scale,
        )
    }
    fn dressing_priority(
        value: impl Fn(u8) -> f32,
        flag: impl Fn(u8) -> bool,
        scale: f32,
    ) -> f32 {
        if flag(2) {
            return 0.;
        }
        // Only the worst open injury contributes alongside current bleeding.
        let severity = [
            (value(32) > 0., 3.75_f32),
            (value(19) > 0. && !flag(8), 3.125),
            (flag(3), 2.1875),
            (flag(39), 1.875),
            (flag(7), 0.9375),
        ]
        .into_iter()
        .find_map(|(active, value)| active.then_some(value))
        .unwrap_or(0.);
        (severity + value(18).max(0.) * (0.2857143 / 10.)) * scale
    }

    fn part_view<'a>(&self, body: &'a [u8], rules: Rules, index: usize) -> Option<PartView<'a>> {
        let mut fields = Vec::new();
        let mut dressing = "";
        let mut splint = "";
        for field in &self.fields {
            // Validate the entire span, including the opaque flags used by
            // the shared injury and pain calculations below.
            let bytes = body.get(field.range.clone())?;
            let value = match field.tag {
                24 | 35 => {
                    let mut input = bytes;
                    let name = std::str::from_utf8(stock::text(&mut input, 128)?).ok()?;
                    if !input.is_empty() {
                        return None;
                    }
                    if field.tag == 24 {
                        dressing = name;
                    } else {
                        splint = name;
                    }
                    continue;
                }
                2 | 3 | 4 | 7 | 8 | 9 | 10 | 11 | 17 | 20 | 25 | 26 | 27 | 29 | 31 | 33 | 39 => {
                    f32::from(*bytes.first()?)
                }
                1 | 12..=14 | 16 | 18 | 19 | 21..=23 | 28 | 30 | 32 | 34 | 36..=38 | 40 | 41 => {
                    f32::from_be_bytes(bytes.try_into().ok()?)
                }
                _ => continue,
            };
            if value != 0. {
                fields.push((field.tag, value));
            }
        }
        let wet = f32::from_be_bytes(body.get(self.wetness..self.wetness + 4)?.try_into().ok()?);
        if wet != 0. {
            fields.push((0, wet));
        }
        // Local Lua row entries only. These never enter the v251 body.
        for (slot, value) in Self::speed_divisors(index).into_iter().enumerate() {
            fields.push((42 + slot as u8, value));
        }
        let scale = damage_scale(index);
        Some(PartView {
            fields,
            dressing,
            splint,
            injured: self.injury(body),
            pain: self.pain(body, rules),
            scale,
            dressing_need: self.dressing_need(body, scale),
        })
    }
}

impl Layout {
    pub(in crate::server::survival) fn foot_injury(&self, body: &[u8]) -> f32 {
        // Alternate sides starting at Groin, preserving the sign
        // used for the limp and the combined magnitude.
        let mut sides = [0.; 2];
        for (i, part) in self.parts.iter().enumerate().skip(10) {
            sides[i % 2] += part.limb_penalty(body, i);
        }
        let total = sides[0] + sides[1];
        if sides[0] > sides[1] { -total } else { total }
    }
}
impl Simulation {
    pub(in crate::server) fn symptoms(&self, owner: OwnerId, body: &[u8]) -> Option<Symptoms> {
        let life = self.lives.get(&owner)?;
        let v = &life.vitals;
        let at = life.layout.main;
        let block = body.get(at..at + MAIN)?;
        Some(Symptoms {
            infection_start: number(block, 26),
            duration: number(block, 30),
            recovering: block[13] == 1,
            apparent: v.apparent_infection(),
            risk: v.cold.risk,
            cold_reduction: v.cold.reduction,
            pain_reduction: v.pain_reduction,
            cold_damage: v.thermal_damage,
        })
    }

    pub(in crate::server) fn part_history(&self, owner: OwnerId) -> Option<[u8; PARTS]> {
        Some(self.lives.get(&owner)?.part_history)
    }

    pub(in crate::server) fn detached_part(index: usize) -> Option<(f32, [f32; 4])> {
        (index < PARTS).then(|| (damage_scale(index), Part::speed_divisors(index)))
    }

    pub(in crate::server) fn injury_metrics(
        values: &[f32; 42],
        scale: f32,
        severity: i32,
    ) -> (bool, f32, f32) {
        let value = |tag: u8| values[usize::from(tag)];
        let flag = |tag| value(tag) == 1.;
        let factor = match severity { 1 => 0.7, 3 => 1.3, _ => 1. };
        (
            Part::has_injury(value, flag),
            Part::injury_pain(value, flag, factor),
            Part::dressing_priority(value, flag, scale),
        )
    }

    pub(in crate::server) fn part_modifiers() -> [[f32; PARTS]; 8] {
        [
            treatment::PAIN_WEIGHT,
            DAMAGE,
            disease::BLEED_WEIGHT,
            exposure::SURFACE,
            thermal::DISTANCE,
            // Umbrella exposure, maximum action and maximum movement cost.
            thermal::UMBRELLA,
            [
                1., 1., 0.6, 0.6, 0.4, 0.4, 0.2, 0.1, 0.4, 0.05, 0.05, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1,
            ],
            [
                0.05, 0.05, 0.1, 0.1, 0.1, 0.1, 0.05, 0.05, 0.25, 0.05, 0.15, 0.4, 0.4, 0.6, 0.6,
                1., 1.,
            ],
        ]
    }

    pub(in crate::server) fn part_views<'a>(
        &self,
        owner: OwnerId,
        body: &'a [u8],
    ) -> Option<Vec<PartView<'a>>> {
        let life = self.lives.get(&owner)?;
        life.layout
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| part.part_view(body, self.rules, index))
            .collect()
    }
}
impl Layout {
    // BodyPartLast copies only the dressing, bite, scratch, cut and
    // soiled dressing flags. Never read through stale body offsets.
    pub(in crate::server::survival) fn remember_parts(&self, body: &[u8]) -> [u8; PARTS] {
        std::array::from_fn(|index| {
            let part = &self.parts[index];
            let bandaged = part.enabled(body, 2);
            u8::from(bandaged)
                | (u8::from(part.enabled(body, 3)) << 1)
                | (u8::from(part.enabled(body, 7)) << 2)
                | (u8::from(part.enabled(body, 39)) << 3)
                | (u8::from(bandaged && part.value(body, 12) <= 0.) << 4)
        })
    }
}
