//! the times programs write into their lines, and whether one repeats the
//! moment its line is stored at

use crate::web::wire::Ms;

const DAY: i64 = 86_400;
/// every timezone is a whole number of these from UTC, in seconds
const ZONE_STEP: i64 = 15 * 60;
/// how far a line's own time may be from the moment it was stored, seconds
const APART: i64 = 60;

/// a time as written, in seconds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// with its timezone: seconds since the epoch
    Exact(i64),
    /// in a timezone it does not name: seconds since the epoch, were it UTC
    Local(i64),
    /// a month and a day with no year, or no day at all: the month if there
    /// is one, its day, and the seconds into it
    Partial(Option<(i64, i64)>, i64),
}

impl Clock {
    /// whether it is the moment `at`, give or take what it takes to store a
    /// line, in some timezone where it names none
    pub fn is(self, at: Ms) -> bool {
        let at = at.0.div_euclid(1_000);
        let local = |seconds: i64| {
            let apart = at - seconds;
            let off = (apart + ZONE_STEP / 2).rem_euclid(ZONE_STEP) - ZONE_STEP / 2;
            apart.abs() <= 14 * 3_600 + APART && off.abs() <= APART
        };
        match self {
            Self::Exact(seconds) => (at - seconds).abs() <= APART,
            Self::Local(seconds) => local(seconds),
            Self::Partial(Some((month, day)), seconds) => {
                let year = 1970 + at.div_euclid(DAY) * 400 / 146_097;
                (year - 1..=year + 1).any(|year| local(days(year, month, day) * DAY + seconds))
            }
            Self::Partial(None, seconds) => {
                let today = at.div_euclid(DAY);
                (today - 1..=today + 1).any(|day| local(day * DAY + seconds))
            }
        }
    }
}

/// a time a text begins with, and how many bytes it takes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub clock: Clock,
    pub len: usize,
}

/// days since the epoch of a date
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// reads a text byte by byte
struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, any: &[u8]) -> Option<u8> {
        let byte = self.peek().filter(|byte| any.contains(byte))?;
        self.at += 1;
        Some(byte)
    }

    /// exactly `width` digits, no more than `most`
    fn number(&mut self, width: usize, most: i64) -> Option<i64> {
        let digits = self.bytes.get(self.at..self.at + width)?;
        let number = digits.iter().try_fold(0, |number, byte| {
            byte.is_ascii_digit()
                .then(|| number * 10 + i64::from(byte - b'0'))
        })?;
        self.at += width;
        (number <= most).then_some(number)
    }

    /// `hh:mm:ss` and any fraction, in seconds
    fn time(&mut self) -> Option<i64> {
        let hour = self.number(2, 23)?;
        self.eat(b":")?;
        let minute = self.number(2, 59)?;
        self.eat(b":")?;
        let second = self.number(2, 60)?;
        let whole = self.at;
        if self.eat(b".,").is_some() {
            let fraction = self.at;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.at += 1;
            }
            if self.at == fraction {
                self.at = whole;
            }
        }
        Some(hour * 3_600 + minute * 60 + second)
    }

    /// `Z`, `-03`, `+0000`, `-03:00`, ` +0000` or ` UTC`, in seconds east
    fn zone(&mut self) -> Option<i64> {
        let start = self.at;
        let zone = self.zone_here();
        if zone.is_none() || !self.ended() {
            self.at = start;
            return None;
        }
        zone
    }

    fn zone_here(&mut self) -> Option<i64> {
        if self.eat(b"Zz").is_some() {
            return Some(0);
        }
        let spaced = self.eat(b" ").is_some();
        if spaced && matches!(self.bytes.get(self.at..self.at + 3)?, b"UTC" | b"GMT") {
            self.at += 3;
            return Some(0);
        }
        let sign = match self.eat(b"+-")? {
            b'+' => 1,
            _ => -1,
        };
        let hours = self.number(2, 14)?;
        self.eat(b":");
        let minutes = match self.number(2, 59) {
            Some(minutes) => minutes,
            None if spaced => return None,
            None => 0,
        };
        Some(sign * (hours * 3_600 + minutes * 60))
    }

    /// a month's or a weekday's short name, as its place in `names`
    fn name(&mut self, names: &[u8]) -> Option<i64> {
        let word = self.bytes.get(self.at..self.at + 3)?;
        let place = names.chunks(3).position(|name| name == word)?;
        self.at += 3;
        Some(place as i64)
    }

    /// whether the time ends here, rather than run into a word or a number
    fn ended(&self) -> bool {
        self.peek()
            .is_none_or(|byte| b" \t]|".contains(&byte) || byte == b':')
    }
}

const MONTHS: &[u8] = b"JanFebMarAprMayJunJulAugSepOctNovDec";
const WEEKDAYS: &[u8] = b"SunMonTueWedThuFriSat";

fn zoned(scan: &mut Scan, seconds: i64) -> Clock {
    match scan.zone() {
        Some(east) => Clock::Exact(seconds - east),
        None => Clock::Local(seconds),
    }
}

/// the time `text` begins with, in any of the ways loggers write one
pub fn leading(text: &str) -> Option<Stamp> {
    let mut scan = Scan {
        bytes: text.as_bytes(),
        at: 0,
    };
    let clock = match *scan.bytes.first()? {
        b'0'..=b'9' => match (scan.bytes.get(2)?, scan.bytes.get(4)?) {
            (b':', _) => Clock::Partial(None, scan.time()?),
            // 12/19 05:50:49
            (b'/', _) => {
                let month = scan.number(2, 12)?;
                scan.eat(b"/")?;
                let day = scan.number(2, 31)?;
                scan.eat(b" ")?;
                Clock::Partial(Some((month, day)), scan.time()?)
            }
            (_, b'-' | b'/') => {
                let year = scan.number(4, 9_999)?;
                scan.eat(b"-/")?;
                let month = scan.number(2, 12)?;
                scan.eat(b"-/")?;
                let day = scan.number(2, 31)?;
                scan.eat(b"T ")?;
                let seconds = days(year, month, day) * DAY + scan.time()?;
                zoned(&mut scan, seconds)
            }
            _ => return None,
        },
        b'A'..=b'Z' => {
            if scan.name(WEEKDAYS).is_some() {
                scan.eat(b",");
                scan.eat(b" ")?;
            }
            let month = scan.name(MONTHS)? + 1;
            scan.eat(b" ")?;
            let day = match scan.eat(b" ") {
                Some(_) => scan.number(1, 9)?,
                None => match scan.number(2, 31) {
                    Some(day) => day,
                    None => scan.number(1, 9)?,
                },
            };
            scan.eat(b" ")?;
            let seconds = scan.time()?;
            let end = scan.at;
            let year = scan.eat(b" ").and_then(|_| scan.number(4, 9_999));
            match year.filter(|_| scan.ended()) {
                Some(year) => Clock::Local(days(year, month, day) * DAY + seconds),
                None => {
                    scan.at = end;
                    Clock::Partial(Some((month, day)), seconds)
                }
            }
        }
        _ => return None,
    };
    scan.ended().then_some(Stamp {
        clock,
        len: scan.at,
    })
}

/// a web server's `25/Dec/2026:15:02:18 +0000`, and how many bytes it takes
pub fn access(text: &str) -> Option<(Clock, usize)> {
    let mut scan = Scan {
        bytes: text.as_bytes(),
        at: 0,
    };
    let day = scan.number(2, 31)?;
    scan.eat(b"/")?;
    let month = scan.name(MONTHS)? + 1;
    scan.eat(b"/")?;
    let year = scan.number(4, 9_999)?;
    scan.eat(b":")?;
    let seconds = days(year, month, day) * DAY + scan.time()?;
    let clock = zoned(&mut scan, seconds);
    (scan.peek() == Some(b']')).then_some((clock, scan.at))
}

/// a text that is a time and nothing else: one a line can begin with, or the
/// seconds, milliseconds, microseconds or nanoseconds since the epoch
pub fn whole(text: &str) -> Option<Clock> {
    let text = text.trim();
    if let Some(stamp) = leading(text) {
        return (stamp.len == text.len()).then_some(stamp.clock);
    }
    let number: f64 = text.parse().ok()?;
    [1.0, 1e3, 1e6, 1e9]
        .into_iter()
        .map(|unit| number / unit)
        // 2001 to 2065
        .find(|seconds| (1e9..3e9).contains(seconds))
        .map(|seconds| Clock::Exact(seconds as i64))
}
