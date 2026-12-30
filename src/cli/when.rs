//! moments and lengths of time, as a command is given them and as an answer
//! tells them. whatever is written here is read here too

use std::{fmt, str::FromStr};

use jiff::{Timestamp, ZonedDateTime, civil, tz::TimeZone};

use crate::web::{query::Refusal, wire::Ms};

const SECOND: i64 = 1_000;
const UNITS: [(char, i64); 5] = [
    ('w', 7 * 24 * 3_600 * SECOND),
    ('d', 24 * 3_600 * SECOND),
    ('h', 3_600 * SECOND),
    ('m', 60 * SECOND),
    ('s', SECOND),
];

/// `90s`, `15m`, `2h13m`, `3d` or `1w`, in milliseconds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Length(pub i64);

impl FromStr for Length {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || format!("{text:?} is not a length of time such as 90s, 15m, 2h, 3d or 1w");
        let mut length = 0_i64;
        let mut rest = text;
        while !rest.is_empty() {
            let digits = rest.find(|c: char| !c.is_ascii_digit()).ok_or_else(wrong)?;
            let (number, after) = rest.split_at(digits);
            let unit = after.chars().next().ok_or_else(wrong)?;
            let (_, unit_ms) = UNITS
                .iter()
                .find(|(name, _)| *name == unit)
                .ok_or_else(wrong)?;
            length = number
                .parse::<i64>()
                .ok()
                .and_then(|number| number.checked_mul(*unit_ms)?.checked_add(length))
                .ok_or_else(wrong)?;
            rest = &after[unit.len_utf8()..];
        }
        (length > 0).then_some(Self(length)).ok_or_else(wrong)
    }
}

/// its two largest units, as nobody needs the seconds of a day
impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut left = self.0.max(0);
        // a week is seven days to whoever reads how long something held
        let units = &UNITS[1..];
        let Some(largest) = units.iter().position(|(_, ms)| left >= *ms) else {
            return f.write_str("0s");
        };
        for (name, ms) in units.iter().skip(largest).take(2) {
            if left >= *ms {
                write!(f, "{}{name}", left / ms)?;
            }
            left %= ms;
        }
        Ok(())
    }
}

/// a moment, as it is given
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// this long before now
    Ago(Length),
    /// the last time a clock on the wall showed it
    Time(civil::Time),
    /// on the clock on the wall
    Local(civil::DateTime),
    At(Timestamp),
}

impl FromStr for When {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if let Ok(length) = text.parse() {
            return Ok(Self::Ago(length));
        }
        let given = text;
        let wrong = || {
            format!(
                "{given:?} is not a moment such as 15m, 14:30, 2026-12-29, \"2026-12-29 14:30:05\" or 2026-12-29T14:30:05-03:00"
            )
        };
        let text = &two_digit_hour(text);
        if text.contains(':') && !text.contains('-') {
            return text.parse().map(Self::Time).map_err(|_| wrong());
        }
        let moment = match (text.parse::<Timestamp>(), text.parse::<civil::DateTime>()) {
            (Ok(at), _) => Self::At(at),
            (_, Ok(local)) => Self::Local(local),
            _ => return Err(wrong()),
        };
        // the stores count nanoseconds since 1970 in 63 bits
        let year = match &moment {
            Self::At(at) => at.to_zoned_datetime(TimeZone::UTC).year(),
            Self::Local(local) => local.year(),
            Self::Ago(_) | Self::Time(_) => return Ok(moment),
        };
        match (1971..2262).contains(&year) {
            true => Ok(moment),
            false => Err(wrong()),
        }
    }
}

/// `8:00` as `08:00`
fn two_digit_hour(text: &str) -> String {
    let hour = text.split(':').next().unwrap_or_default();
    let before = hour.trim_end_matches(|c: char| c.is_ascii_digit());
    match hour.len() < text.len() && hour.len() - before.len() == 1 {
        true => format!("{before}0{}", &text[before.len()..]),
        false => text.to_owned(),
    }
}

/// the clock on the wall where the reader is, at one moment
pub struct Clock {
    zone: TimeZone,
    pub now: Ms,
}

impl Clock {
    pub fn new(zone: &TimeZone, now: Ms) -> Self {
        Self {
            zone: zone.clone(),
            now,
        }
    }

    /// the moment `when` is
    pub fn at(&self, when: &When) -> Ms {
        let local = |local: civil::DateTime| {
            let zoned = local.to_zoned_datetime(self.zone.clone());
            Ms(zoned.map_or(self.now.0, |zoned| zoned.timestamp().as_millisecond()))
        };
        match when {
            When::Ago(Length(length)) => Ms(self.now.0.saturating_sub(*length).max(0)),
            When::At(at) => Ms(at.as_millisecond()),
            When::Local(datetime) => local(*datetime),
            When::Time(time) => {
                let today = self.zoned(self.now).date();
                let at = local(today.to_datetime(*time));
                match (at <= self.now, today.yesterday()) {
                    (false, Ok(yesterday)) => local(yesterday.to_datetime(*time)),
                    _ => at,
                }
            }
        }
    }

    /// the time from `since` to `until`, or to now, refused when it is none
    pub fn window(
        &self,
        since: Option<&When>,
        until: Option<&When>,
    ) -> Result<(Option<Ms>, Option<Ms>), Refusal> {
        let (since, until) = (since.map(|at| self.at(at)), until.map(|at| self.at(at)));
        let end = until.map_or(self.now, |until| until.min(self.now));
        match since {
            Some(since) if since >= end => Err(Refusal::Invalid(format!(
                "there is no time from {} to {}{}",
                self.moment(since),
                self.moment(end),
                if end == self.now {
                    ", which is now"
                } else {
                    ""
                },
            ))),
            _ => Ok((since, until)),
        }
    }

    fn zoned(&self, at: Ms) -> ZonedDateTime {
        Timestamp::from_millisecond(at.0)
            .unwrap_or_default()
            .to_zoned_datetime(self.zone.clone())
    }

    fn write(&self, at: Ms, format: &str) -> String {
        self.zoned(at).strftime(format).to_string()
    }

    /// `20:52:11`
    pub fn time(&self, at: Ms) -> String {
        self.write(at, "%H:%M:%S")
    }

    /// the time alone when it is today's, else the day with it
    pub fn near(&self, at: Ms) -> String {
        match self.day(at) == self.day(self.now) {
            true => self.time(at),
            false => self.moment(at),
        }
    }

    /// `2026-12-29`
    pub fn day(&self, at: Ms) -> String {
        self.write(at, "%Y-%m-%d")
    }

    /// `2026-12-29 20:52:11`
    pub fn moment(&self, at: Ms) -> String {
        self.write(at, "%Y-%m-%d %H:%M:%S")
    }

    /// the moment to the millisecond, for a command to take
    pub fn exact(&self, at: Ms) -> String {
        self.write(at, "%Y-%m-%dT%H:%M:%S%.f%:z")
    }

    /// now, which heads an answer: `2026-12-29 20:52:11 (-03:00)`
    pub fn head(&self) -> String {
        self.write(self.now, "%Y-%m-%d %H:%M:%S (%:z)")
    }

    /// `2026-12-29 19:52:11 to 20:52:11 (-03:00)`, each day told once
    pub fn stretch(&self, from: Ms, to: Ms) -> String {
        let offset = |at| self.write(at, " (%:z)");
        let (from_offset, to_offset) = (offset(from), offset(to));
        format!(
            "{}{} to {}{to_offset}",
            self.moment(from),
            match from_offset == to_offset {
                true => "",
                false => &from_offset,
            },
            match self.day(from) == self.day(to) {
                true => self.time(to),
                false => self.moment(to),
            },
        )
    }
}
