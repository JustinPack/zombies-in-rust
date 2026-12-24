//! The prepared day length maps the application's *active* milliseconds to
//! world time. Wall-clock downtime and empty-server ticks never count.
use super::*;
use crate::persistence::stock::ClockCommit;
use crate::simulation::{TICK_MS, TickReport};
mod view;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
const RESET: u64 = 7 * HOUR;
const SAVE_INTERVAL: u64 = 15_000;
fn invalid() -> io::Error {
    io::Error::other("invalid prepared clock or elapsed time")
}

#[derive(Clone, Copy)]
struct Date {
    day: u32,
    month: u32,
    year: u32,
}
impl Date {
    fn length(self) -> u32 {
        match self.month {
            1 if self.year.is_multiple_of(4)
                && (!self.year.is_multiple_of(100) || self.year.is_multiple_of(400)) =>
            {
                29
            }
            1 => 28,
            3 | 5 | 8 | 10 => 30,
            _ => 31,
        }
    }
    fn after(mut self, mut days: u32) -> Option<Self> {
        // Both the stock month and day-of-month are zero based.
        if !(1..=9999).contains(&self.year) || self.month >= 12 || self.day >= self.length() {
            return None;
        }
        while self.day + days >= self.length() {
            days -= self.length() - self.day;
            self.day = 0;
            self.month += 1;
            if self.month == 12 {
                self.year += 1;
                self.month = 0;
                if self.year > 9999 {
                    return None;
                }
            }
        }
        self.day += days;
        Some(self)
    }
}
#[derive(Clone, Copy)]
pub(super) struct Rules {
    pub(super) radius: i32,
    pub(super) vertical: i32,
    pub(super) consumption: f32,
    pub(super) exterior: bool,
    pub(super) water_shut: i32,
    pub(super) bulb_life: f64,
    pub(super) rot_speed: f32,
    date: Date,
    nights: u32,
    start: u64,
    multiplier: f32,
    initial_last_hour: f32,
    prior_days: u32,
    day_ms: u64,
    shut: i32,
}
impl Rules {
    pub(super) fn initial_hour(&self) -> f32 {
        let start = u64::from(self.nights) * DAY + (self.start + DAY - RESET) % DAY;
        (start as f64 / HOUR as f64) as f32
    }
    pub(super) fn new(saved: &[u8], length: u32, months: u32, shut: i32) -> Option<Self> {
        let n = |at: usize| Some(u32::from_be_bytes(saved.get(at..at + 4)?.try_into().ok()?));
        let multiplier = f32::from_bits(n(0)?);
        let last = f32::from_bits(n(12)?);
        let hour = f32::from_bits(n(16)?);
        let nights = n(4)?;
        if !(0.0..24.0).contains(&hour)
            || nights > 3_650_000
            || !(1..=13).contains(&months)
            || shut < -1
            || multiplier != 1.0
        {
            return None;
        }
        let minutes = match length {
            1 => 15,
            2 => 30,
            3 => 60,
            4 => 90,
            5..=27 => (length - 3) * 60,
            _ => return None,
        };
        let date = Date {
            day: n(20)?,
            month: n(24)?,
            year: n(28)?,
        }
        .after(0)?;
        Some(Self {
            radius: 20,
            vertical: 3,
            consumption: 0.1,
            exterior: true,
            water_shut: 14,
            bulb_life: 1.,
            rot_speed: 1.,
            date,
            nights,
            start: (f64::from(hour) * HOUR as f64).round() as u64,
            multiplier,
            initial_last_hour: if (0.0..24.).contains(&last) { last } else { hour },
            prior_days: (months - 1) * 30,
            day_ms: u64::from(minutes) * 60_000,
            shut,
        })
    }
    fn at(self, ms: u64) -> io::Result<Instant> {
        let elapsed = u64::try_from(u128::from(ms) * u128::from(DAY) / u128::from(self.day_ms))
            .map_err(|_| invalid())?;
        if elapsed > DAY * 3_650_000 {
            return Err(invalid());
        }
        let time = self.start + elapsed;
        let age = (self.start + DAY - RESET) % DAY + elapsed;
        let nights = self.nights + (age / DAY) as u32;
        let age_days = f64::from(nights + self.prior_days) + (age % DAY) as f64 / DAY as f64;
        Ok(Instant {
            nights,
            days: (time / DAY) as u32,
            // Rounding the final millisecond to 24.0 would signal a
            // midnight event while the date still belongs to yesterday.
            hour: (((time % DAY) as f64 / HOUR as f64) as f32).min(24f32.next_down()),
            age_seconds: u64::from(nights + self.prior_days) * 86400 + (age % DAY) / 1000,
            water: age_days < f64::from(self.water_shut),
            age_hours: (nights + self.prior_days) * 24 + ((age % DAY) / HOUR) as u32,
            grid: age_days as f32 <= self.shut as f32,
        })
    }
}
#[derive(Clone, Copy)]
struct Instant {
    age_seconds: u64,
    water: bool,
    age_hours: u32,
    nights: u32,
    days: u32,
    hour: f32,
    grid: bool,
}
impl Instant {
    fn packet(self) -> Vec<u8> {
        crate::server::network_frame::PacketKind::record_sync_clock(false,self.hour,self.nights as i32)
    }
}
pub(super) struct Clock {
    rules: Rules,
    // Raw active ticks since recovery. The persisted timestamp instead
    // advances by the speed in effect during each individual interval.
    last_report: u64,
    ms: u64,
    saved: Option<u64>,
    saved_weather: Option<String>,
    weather: Option<climate::WeatherCheckpoint>,
    now: Instant,
    date: Date,
    last_hour: f32,
    // Duration of the last active host update. No wall-clock catch-up.
    frame_ms: u64,
    // VM frame guards advance once per active world step, independent of callback delivery.
    frame_no: i32,
}
impl Clock {
    pub(super) fn open(rules: Rules, store: &CheckpointStore) -> io::Result<Self> {
        let saved = store.active_ms().map_err(io::Error::other)?;
        let saved_weather = store.weather_record().map_err(io::Error::other)?;
        if saved.is_none() && saved_weather.is_some() {
            return Err(invalid());
        }
        let ms = saved.unwrap_or_default();
        let now = rules.at(ms)?;
        let date = rules.date.after(now.days).ok_or_else(invalid)?;
        Ok(Self {
            rules,
            last_report: 0,
            ms,
            saved,
            saved_weather,
            weather: None,
            now,
            date,
            last_hour: if ms == 0 { rules.initial_last_hour } else { now.hour },
            frame_ms: 0,
            frame_no: 0,
        })
    }
    // Food.lastAged uses the 07:00 world clock, without the sandbox
    // TimeSinceApo offset used by utility shutoff calculations.
    pub(super) fn food_time(&self) -> (f32, f32, f32) {
        let r = self.rules;
        let now = self.now.age_seconds - u64::from(r.prior_days) * 86400;
        (r.initial_hour(), (now as f64 / 3600.) as f32, r.rot_speed)
    }
    pub(super) fn ambient_food_age(&self) -> f32 {
        (f64::from(self.food_time().1) / 24. + f64::from(self.rules.prior_days)) as f32 * self.rules.rot_speed
    }
    pub(super) fn food_climate(&self) -> (i32, u32, f32) {
        (self.rules.shut, self.rules.prior_days, self.rules.day_ms as f32 / 60_000.)
    }
    pub(super) fn age_minutes(&self) -> u64 {
        self.now.age_seconds / 60
    }
    pub(super) fn nights_survived(&self) -> u32 {
        self.now.nights
    }
    pub(super) fn radio_silence(&self) -> bool {
        // Radio starts with whole months at 30.5 days each. Its subsequent
        // counter advances at midnight rather than the survival clock's 07:00.
        let prior = (self.rules.prior_days / 30 * 61) / 2;
        prior + self.rules.nights + self.now.days > 14
    }
    // Fitness.exeTimer stores calendar milliseconds. Use the prepared
    // Gregorian date in UTC, independent of host wall time or timezone.
    pub(super) fn calendar_ms(&self) -> i64 {
        // GameTime passes its zero-based day directly to Calendar.set,
        // which interprets day 0 as the end of the preceding month.
        let days = self.date.epoch_day() - 1;
        let minute = (self.age_minutes() + 7 * 60) % 1440;
        (days * 1440 + minute as i64) * 60_000
    }
    pub(super) fn queue_date(&self)->[u8;6] {
        let [hi,lo]=(self.date.year as u16).to_be_bytes();
        [(self.now.hour.fract()*60.) as u8,self.now.hour as u8,
            self.date.day as u8,self.date.month as u8,hi,lo]
    }
    pub(super) fn age_seconds(&self) -> u64 {
        self.now.age_seconds
    }
    pub(super) fn water(&self) -> bool {
        self.now.water
    }
    pub(super) fn age_hours(&self) -> u32 {
        self.now.age_hours
    }
    pub(super) fn bulb_life(&self) -> f64 {
        self.rules.bulb_life
    }
    pub(super) fn grid_minutes(&self) -> u64 {
        self.age_minutes().min(self.rules.shut.max(0) as u64 * 1440)
    }
    pub(super) fn grid(&self) -> bool {
        self.now.grid
    }
    pub(super) fn speed(&self) -> u8 { self.rules.multiplier as u8 }
    pub(super) fn set_speed(&mut self, rate:u8) {
        self.rules.multiplier=f32::from(rate);
    }
    pub(super) fn speed_packet(&self)->Vec<u8> {
        let current=self.step().into_iter().find(|(name,_)| *name=="Multiplier").unwrap().1;
        crate::server::network_frame::PacketKind::record_set_multiplier(current)
    }
    pub(super) fn project(&self, body: &mut [u8]) {
        body[..4].copy_from_slice(&self.rules.multiplier.to_be_bytes());
        if self.ms == 0 {
            return;
        }
        body[4..8].copy_from_slice(&self.now.nights.to_be_bytes());
        body[12..16].copy_from_slice(&self.last_hour.to_be_bytes());
        body[16..20].copy_from_slice(&self.now.hour.to_be_bytes());
        for (at, value) in [
            (20, self.date.day),
            (24, self.date.month),
            (28, self.date.year),
        ] {
            body[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
    }
    pub(super) fn saved_weather(&self) -> Option<&str> {
        self.saved_weather.as_deref()
    }
    pub(super) fn stage_weather(&mut self, state: climate::WeatherCheckpoint) {
        self.weather = Some(state);
    }
    pub(super) fn commit_weather_control(
        &mut self,store:&CheckpointStore,state:climate::WeatherCheckpoint,
    )->io::Result<()> {
        let image=state.encode_weather(self.ms)?;
        if self.saved!=Some(self.ms) || self.saved_weather.as_ref()!=Some(&image) {
            store.save_active_ms(self.pending_change(&image)).map_err(io::Error::other)?;
            self.saved=Some(self.ms);
            self.saved_weather=Some(image);
        }
        self.stage_weather(state);
        Ok(())
    }
    fn pending_weather(&self) -> io::Result<Option<String>> {
        if self.ms == self.saved.unwrap_or_default() {
            return Ok(None);
        }
        self.weather.as_ref().ok_or_else(invalid)?.encode_weather(self.ms).map(Some)
    }
    fn pending_change<'a>(&'a self, weather: &'a str) -> ClockCommit<'a> {
        ClockCommit {
            prior: self.saved, now: self.ms,
            weather_before: self.saved_weather.as_deref(), weather,
        }
    }
    pub(super) fn checkpoint<'a>(
        &mut self,
        store: &CheckpointStore,
        updates: impl IntoIterator<Item = crate::persistence::stock::ActiveCharacter<'a>>,
    ) -> io::Result<()> {
        let record = self.pending_weather()?;
        let change = record.as_deref().map(|s| self.pending_change(s));
        store.checkpoint_active_characters(updates, change).map_err(io::Error::other)?;
        if let Some(weather) = record {
            self.saved = Some(self.ms);
            self.saved_weather = Some(weather);
        }
        Ok(())
    }
    pub(super) fn save(&mut self, store: &CheckpointStore) -> io::Result<()> {
        if let Some(weather) = self.pending_weather()? {
            store
                .save_active_ms(self.pending_change(&weather))
                .map_err(io::Error::other)?;
            self.saved = Some(self.ms);
            self.saved_weather = Some(weather);
        }
        Ok(())
    }
    pub(super) fn advance(
        &mut self,
        report: &TickReport,
        app: &Application,
    ) -> io::Result<(Option<Vec<u8>>, bool)> {
        let raw = report
            .total_ticks
            .checked_mul(TICK_MS)
            .and_then(|whole| whole.checked_add(report.remainder_ms))
            .ok_or_else(invalid)?;
        let delta=raw.checked_sub(self.last_report).ok_or_else(invalid)?;
        let ms=delta.checked_mul(u64::from(self.speed()))
            .and_then(|elapsed|self.ms.checked_add(elapsed)).ok_or_else(invalid)?;
        if self.ms == ms {
            self.last_report=raw;
            self.frame_ms=delta;
            if delta!=0 {self.frame_no=self.frame_no.wrapping_add(1)}
            return Ok((None, app.sessions().active_in_world_players() == 0));
        }
        let next = self.rules.at(ms)?;
        let boundary = next.water != self.now.water
            || next.grid != self.now.grid
            || next.nights != self.now.nights
            || next.days != self.now.days;
        let sync = boundary || self.ms / 10_000 != ms / 10_000;
        self.date = self
            .date
            .after(next.days.checked_sub(self.now.days).ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
        self.last_report=raw;
        self.frame_ms=delta;
        self.frame_no = self.frame_no.wrapping_add(1);
        self.last_hour = self.now.hour;
        self.ms = ms;
        self.now = next;
        let due = boundary || ms - self.saved.unwrap_or_default() >= SAVE_INTERVAL;
        Ok((sync.then(|| next.packet()), due))
    }
}
