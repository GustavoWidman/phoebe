//! the moments a chart and a trend have values at, and how precise those
//! values are, the same for the real fleet and the simulated one

use super::wire::{Metric, Ms};

/// the scrape interval, the finest step worth asking for
pub const SCRAPE: i64 = 15_000;
/// points in a chart: at most about this many, whatever its range
const POINTS: i64 = 240;

/// evenly spaced moments, each a whole number of steps since the epoch, so
/// two charts of one range asked for within a step share every point
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// the first point
    pub from: i64,
    pub step: i64,
    pub points: usize,
}

impl Grid {
    /// the step that puts about [POINTS] across `span` ms, whole scrapes
    fn step(span: i64) -> i64 {
        (span.max(1) as u64).div_ceil((POINTS * SCRAPE) as u64) as i64 * SCRAPE
    }

    /// the last `span` ms up to `now`. every point covers the step before
    /// it, so the last one is never a step still going on
    pub fn last(span: i64, now: i64) -> Self {
        let step = Self::step(span);
        let points = (span / step).max(1);
        let to = now.div_euclid(step) * step;
        Self {
            from: to - (points - 1) * step,
            step,
            points: points as usize,
        }
    }

    /// every whole step from `from` to `to`, and at least one
    pub fn between(from: i64, to: i64) -> Self {
        let step = Self::step(to - from);
        let first = (from + step - 1).div_euclid(step) * step;
        Self {
            from: first,
            step,
            points: ((to - first).div_euclid(step) + 1).max(1) as usize,
        }
    }

    pub fn to(&self) -> i64 {
        self.at(self.points - 1)
    }

    pub fn at(&self, index: usize) -> i64 {
        self.from + index as i64 * self.step
    }

    pub fn times(&self) -> impl Iterator<Item = i64> + use<> {
        let grid = *self;
        (0..grid.points).map(move |index| grid.at(index))
    }

    /// which point `at` is, if it is one
    pub fn index(&self, at: i64) -> Option<usize> {
        let steps = (at - self.from).div_euclid(self.step);
        (0..self.points as i64)
            .contains(&steps)
            .then_some(steps as usize)
            .filter(|index| self.at(*index) == at)
    }

    /// the spans around each run of `flags` that holds: from the last point
    /// before it to the first after, as a line drawn over the points leaves
    /// its gap
    pub fn spans(&self, flags: &[bool]) -> Vec<(Ms, Ms)> {
        let mut spans = Vec::new();
        let mut start = None;
        for (i, flag) in flags.iter().enumerate() {
            match (flag, start) {
                (true, None) => start = Some(i.saturating_sub(1)),
                (false, Some(from)) => {
                    spans.push((Ms(self.at(from)), Ms(self.at(i))));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(from) = start {
            spans.push((Ms(self.at(from)), Ms(self.to())));
        }
        spans
    }
}

/// a day in half hours, which start on the half hour, the last still going on
pub struct Buckets;

impl Buckets {
    pub const COUNT: usize = 48;
    pub const STEP: i64 = 30 * 60_000;

    /// when the first bucket starts at `now`
    pub fn from(now: i64) -> i64 {
        now.div_euclid(Self::STEP) * Self::STEP - (Self::COUNT as i64 - 1) * Self::STEP
    }
}

/// `value` to `digits` decimals
fn round(value: f64, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    // adding zero turns a -0 into 0
    (value * scale).round() / scale + 0.0
}

/// how a number is rounded for the wire, by what it counts
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// 0 to 1, to 4 decimals
    Fraction,
    /// milliseconds, to 1 decimal
    Millis,
    /// whole bytes, or bytes per second
    Bytes,
    /// a load average, to 2 decimals
    Load,
    /// degrees Celsius, to 1 decimal
    Celsius,
}

impl Unit {
    pub fn of(metric: Metric) -> Self {
        match metric {
            Metric::Cpu | Metric::Mem | Metric::Swap | Metric::Disk => Self::Fraction,
            Metric::Load => Self::Load,
            Metric::Net | Metric::Io => Self::Bytes,
            Metric::Temp => Self::Celsius,
            Metric::Latency => Self::Millis,
        }
    }

    pub fn round(self, value: f64) -> f64 {
        match self {
            Self::Fraction => round(value.clamp(0.0, 1.0), 4),
            Self::Millis | Self::Celsius => round(value, 1),
            Self::Bytes => round(value.max(0.0), 0),
            Self::Load => round(value, 2),
        }
    }
}

/// the middle of `values`, or the mean of the two in the middle
pub fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[n / 2]),
        n => Some((values[n / 2 - 1] + values[n / 2]) / 2.0),
    }
}
