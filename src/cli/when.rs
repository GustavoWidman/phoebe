//! moments and lengths of time, as they are written. whatever is written here
//! can be given back to a command

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

use crate::web::wire::Ms;

/// the clock on the wall where the reader is
pub struct Clock {
    zone: TimeZone,
    now: Ms,
}

impl Clock {
    pub fn new(zone: &TimeZone, now: Ms) -> Self {
        Self {
            zone: zone.clone(),
            now,
        }
    }

    fn zoned(&self, at: Ms) -> ZonedDateTime {
        Timestamp::from_millisecond(at.0)
            .unwrap_or_default()
            .to_zoned_datetime(self.zone.clone())
    }

    /// `2026-12-29 20:52:11 (-03:00)`, which heads an answer
    pub fn head(&self) -> String {
        let now = self.zoned(self.now);
        now.strftime("%Y-%m-%d %H:%M:%S (%:z)").to_string()
    }
}
