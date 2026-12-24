//! Signed per-character inactivity timers from the dedicated XP events.
//! The caller supplies only ten-minute boundaries crossed while connected.
use super::*;
use starter::Inactivity;

const PASSIVES: [&str; 2] = ["Strength", "Fitness"];

impl Inactivity {
    pub(super) fn credit(&mut self, skill: &str) {
        if let Some(index) = PASSIVES.iter().position(|&name| name == skill) {
            self.minutes[index] = (self.minutes[index] - 3000).max(-50000);
        }
    }

    fn advance_timer(&mut self, index: usize) -> bool {
        let next = self.minutes[index] + 10;
        self.minutes[index] = if next > 31000 { 0 } else { next };
        if next <= 20000 || self.period[index] == next / 1200 {
            return false;
        }
        self.period[index] = next / 1200;
        true
    }
}

impl Progress {
    fn inactivity_loss(
        &mut self,
        skill: &str,
        vitals: &mut Vitals,
        rates: &Rates,
        asleep: bool,
    ) -> io::Result<()> {
        if !asleep && self.points(skill) > 0. {
            let award = Award {
                skill: skill.to_owned(),
                amount: -1.,
                raw: false,
            };
            self.apply(&award, vitals, rates, true)?;
        }
        // XpUpdate also checks the remaining level against its threshold
        // after the award. This handles an already underfunded level.
        let level = self.level(skill);
        if level != 0
            && self.points(skill) < threshold(skill, level)
            && self.passive_level(skill, level - 1)?
        {
            self.levels.insert(skill.to_owned(), level - 1);
            if skill == "Fitness" {
                vitals.stats[5] = f32::from(level - 1) / 5. - 1.;
            }
        }
        Ok(())
    }
}

pub(in crate::server::survival) fn ten_minutes(
    body: &mut Vec<u8>,
    count: u32,
    rates: &Rates,
) -> io::Result<bool> {
    let (mut timers, descriptor) = Inactivity::prefix(body).ok_or_else(invalid)?;
    let mut due = Vec::new();
    for _ in 0..count {
        for (index, skill) in PASSIVES.into_iter().enumerate() {
            if timers.advance_timer(index) {
                due.push(skill);
            }
        }
    }
    let mut changed = false;
    if !due.is_empty() {
        let (mut layout, mut vitals) = load(body)?;
        let asleep = layout.asleep(body);
        let original = layout.progress.encode();
        for skill in due {
            layout
                .progress
                .inactivity_loss(skill, &mut vitals, rates, asleep)?;
        }
        let encoded = layout.progress.encode();
        if original != encoded {
            changed = true;
            layout.project(body, &vitals);
            body.splice(layout.xp, encoded);
        }
    }
    timers.store(body, descriptor);
    Ok(changed)
}
