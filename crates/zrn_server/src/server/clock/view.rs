//! Character and utility clocks share one monotonic host clock. Script
//! views follow the stock floating-point clock, including its 07:00 reset.
use super::*;

// All calendar views use the same Gregorian UTC epoch as fitness.
// A calendar's day is one-based, while Date stores a zero-based day.
fn january_first(year: u32) -> i64 {
    let previous = i64::from(year) - 1;
    365 * previous + previous / 4 - previous / 100 + previous / 400 - 719_162
}

impl Date {
    pub(super) fn epoch_day(self) -> i64 {
        let mut days = january_first(self.year) + i64::from(self.day);
        for month in 0..self.month {
            days += i64::from(Date { month, ..self }.length());
        }
        days
    }
}

impl Clock {
    pub(in crate::server) fn civil_day(&self) -> i64 {
        self.date.epoch_day()
    }

    // Calendar.set(y,m,d,h,m) is lenient about underflow and overflow
    // and preserves the old seconds and milliseconds.
    pub(in crate::server) fn calendar_set(
        old_ms: i64, year: i32, month: i32, day: i32, hour: i32, minute: i32,
    ) -> Option<i64> {
        let year = year.checked_add(month.div_euclid(12))?;
        if !(1..=9999).contains(&year) {
            return None;
        }
        let first = Date {
            year: year as u32,
            month: month.rem_euclid(12) as u32,
            day: 0,
        };
        let days = first.epoch_day() + i64::from(day) - 1;
        let minutes = days * 1440 + i64::from(hour) * 60 + i64::from(minute);
        let stamp = minutes * 60_000 + old_ms.rem_euclid(60_000);
        Self::calendar_fields(stamp).map(|_| stamp)
    }

    // java.util.Calendar's field order. Week one contains January 1,
    // and Sunday starts a week. Use Euclidean division before 1970.
    pub(in crate::server) fn calendar_fields(stamp: i64) -> Option<[i32; 17]> {
        let days = stamp.div_euclid(DAY as i64);
        if !(january_first(1)..january_first(10_000)).contains(&days) {
            return None;
        }
        let (mut year, mut next) = (1, 10_000);
        while next - year > 1 {
            let mid = year + (next - year) / 2;
            if days < january_first(mid) {
                next = mid;
            } else {
                year = mid;
            }
        }
        let ordinal = (days - january_first(year)) as u32;
        let date = Date { year, month: 0, day: 0 }.after(ordinal)?;
        let weekday = (days + 4).rem_euclid(7) as i32;
        let day = date.day as i32;
        let week_of_year = if days - i64::from(weekday) + 7 > january_first(next) {
            1
        } else {
            (ordinal as i32 + 6 - weekday) / 7 + 1
        };
        let time = stamp.rem_euclid(DAY as i64) as i32;
        let hour = time / 3_600_000;
        Some([
            1, year as i32, date.month as i32, week_of_year,
            (day + 6 - weekday) / 7 + 1, day + 1, ordinal as i32 + 1,
            weekday + 1, day / 7 + 1, hour / 12, hour % 12, hour,
            time / 60_000 % 60, time / 1000 % 60, time % 1000, 0, 0,
        ])
    }

    pub(in crate::server) fn month_length(year: i32, month: i32) -> Option<u32> {
        if !(1..=9999).contains(&year) || !(0..12).contains(&month) {
            return None;
        }
        Some(
            Date {
                year: year as u32,
                month: month as u32,
                day: 0,
            }
            .length(),
        )
    }

    pub(in crate::server) fn script_age(&self) -> f32 {
        let tod = self.now.hour;
        self.now.nights as f32 * 24. + if tod >= 7. { tod - 7. } else { tod + 17. }
    }

    fn display_minute(&self) -> i32 {
        (self.now.hour.fract() * 60.) as i32
    }

    pub(in crate::server) fn event_minute(&self) -> u64 {
        // Calendar events turn over at midnight. A fractional f32
        // minute may roll over one host tick after integral world time.
        u64::from(self.now.days) * 1440
            + self.now.hour.trunc() as u64 * 60
            + self.display_minute() as u64
    }

    pub(in crate::server) fn erosion_intervals(&self) -> (u64, u32) {
        // The bound erosion section already contains its original
        // counters. Count only subsequent ten-minute boundaries.
        let start = self.rules.start / 600_000;
        ((self.event_minute() / 10).saturating_sub(start), self.now.days)
    }

    pub(in crate::server) fn script_time(&self) -> [(&'static str, f64); 15] {
        let t = self.now.hour;
        let hours = (t * 3600.).floor() as i32 / 3600;
        let minute = self.display_minute();
        let age = self.script_age();
        let minutes_per_day = self.rules.day_ms as f32 / 60_000.;
        // Keep the existing UTC day-zero convention for the calendar.
        // The stock minute uses the fractional f32 hour, which can differ
        // slightly from the host's integral elapsed minute at boundaries.
        let day_start = self.calendar_ms().div_euclid(86_400_000) * 86_400_000;
        let stamp = day_start + (i64::from(t as i32) * 60 + i64::from(minute)) * 60_000;
        [
            ("Day", self.date.day as f64),
            ("Month", self.date.month as f64),
            ("Year", self.date.year as f64),
            ("TimeOfDay", t as f64),
            ("LastTimeOfDay", self.last_hour as f64),
            ("Hour", hours as f64),
            ("Minutes", minute as f64),
            ("MinutesPerDay", minutes_per_day as f64),
            ("NightsSurvived", self.now.nights as f64),
            ("WorldAgeHours", age as f64),
            (
                "WorldAgeDaysSinceBegin",
                f64::from(age) / 24. + f64::from(self.rules.prior_days),
            ),
            (
                "MinutesStamp",
                ((age as i64) * 60 + i64::from(minute)) as f64,
            ),
            ("TimeInMillis", stamp as f64),
            ("DeltaMinutesPerDay", f64::from(30. / minutes_per_day)),
            ("FrameNo", f64::from(self.frame_no)),
        ]
    }

    pub(in crate::server) fn scaled_frame_seconds(&self) -> f32 {
        (1f32 / 60.) * (self.rules.multiplier * (self.frame_ms as f32 / 1000. * 60.))
    }

    pub(in crate::server) fn active_timestamp(&self) -> u64 {
        self.ms
    }

    pub(in crate::server) fn step(&self) -> [(&'static str, f32); 13] {
        // Use simulated active time between updates. The server currently
        // has no fast-forward, object-specific time scale or debug slomo.
        let speed = self.frame_ms as f32 / 1000. * 60.;
        let unmodded = self.rules.multiplier * speed;
        let standard = unmodded * 0.8;
        let menu = speed * 0.8;
        // No manual frame skips. The dedicated server samples one
        // frame interval per active update, independently of the menu.
        let server = self.rules.multiplier * (10. * (self.frame_ms as f32 / 1000.)) * 0.5 * 1.6;
        let delta = standard / 0.8 / 60.;
        let real = (1f32 / 60.) * speed;
        let ratio = 1440. / (self.rules.day_ms as f32 / 60_000.);
        [
            ("RealworldSecondsSinceLastUpdate", real),
            ("MultipliedSecondsSinceLastUpdate", self.scaled_frame_seconds()),
            ("PhysicsSecondsSinceLastUpdate", real),
            ("GameWorldSecondsSinceLastUpdate", delta * ratio),
            ("Multiplier", standard),
            ("TimeDelta", delta),
            ("ThirtyFPSMultiplier", standard / 1.6),
            ("UnmoddedMultiplier", unmodded),
            ("ServerMultiplier", server),
            ("TrueMultiplier", self.rules.multiplier),
            ("MultiplierInMenu", menu),
            ("ThirtyFPSMultiplierInMenu", menu / 1.6),
            ("TimeDeltaInMenu", menu / 0.8 / 60.),
        ]
    }
}
