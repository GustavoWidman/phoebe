//! values over time, kept as far as they were asked for. what was measured
//! does not change, so a window that moves on, back or out only asks for the
//! points it adds

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::time::Instant;

use crate::web::{
    grid::Grid,
    wire::{LogVolume, Ms, Trends},
};

/// lists of values that all lie on one grid
pub trait Strip: Clone {
    type Value;

    fn grid(&self) -> Grid;
    fn set_grid(&mut self, grid: &Grid);
    /// every list, in one order
    fn columns(&mut self) -> Vec<&mut Vec<Self::Value>>;
}

impl Strip for Trends {
    type Value = Option<f64>;

    fn grid(&self) -> Grid {
        Grid {
            from: self.from.0,
            step: self.step_ms,
            points: self.points as usize,
        }
    }

    fn set_grid(&mut self, grid: &Grid) {
        self.from = Ms(grid.from);
        self.points = grid.points as u32;
    }

    fn columns(&mut self) -> Vec<&mut Vec<Option<f64>>> {
        let machines = self.machines.iter_mut().flat_map(|machine| {
            [
                &mut machine.up,
                &mut machine.cpu,
                &mut machine.mem,
                &mut machine.disk,
                &mut machine.swap,
                &mut machine.load,
                &mut machine.temp,
                &mut machine.rx,
                &mut machine.tx,
                &mut machine.read,
                &mut machine.write,
            ]
        });
        let services = self.services.iter_mut();
        let services = services.flat_map(|service| [&mut service.up, &mut service.latency]);
        machines.chain(services).collect()
    }
}

impl Strip for LogVolume {
    type Value = u32;

    fn grid(&self) -> Grid {
        Grid {
            from: self.from.0,
            step: self.step_ms,
            points: self.error.len(),
        }
    }

    fn set_grid(&mut self, grid: &Grid) {
        self.from = Ms(grid.from);
    }

    fn columns(&mut self) -> Vec<&mut Vec<u32>> {
        vec![&mut self.error, &mut self.warn, &mut self.other]
    }
}

/// what is known at one step: one stretch without a gap
#[derive(Debug)]
pub struct Tape<T>(Option<T>);

impl<T> Default for Tape<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Strip> Tape<T> {
    /// at most about this many points are kept, enough for a window to move
    /// about without asking for what it held again
    const LONGEST: usize = 720;

    /// what has to be asked for before [Tape::on] can answer: nothing, a
    /// stretch on either side of what is known, or all of `grid`. in parts of
    /// `most` points, each beside what is known once those before it are
    pub fn missing(&self, grid: &Grid, most: usize) -> Vec<Grid> {
        let step = grid.step;
        let from = |from: i64, points: usize| Grid { from, step, points };
        let later = |start: i64, points: usize| {
            (0..points).step_by(most).map(move |done| {
                let points = most.min(points - done);
                from(start + done as i64 * step, points)
            })
        };
        let known = match self.0.as_ref().map(T::grid) {
            Some(known) if grid.from <= known.to() + step && grid.to() >= known.from - step => {
                known
            }
            _ => return later(grid.from, grid.points).collect(),
        };
        let before = ((known.from - grid.from) / step).max(0) as usize;
        let after = ((grid.to() - known.to()) / step).max(0) as usize;
        let earlier = (0..before).step_by(most).map(|done| {
            let points = most.min(before - done);
            from(known.from - (done + points) as i64 * step, points)
        });
        earlier.chain(later(known.to() + step, after)).collect()
    }

    /// takes in a stretch that was missing. one that does not touch what is
    /// known replaces it
    pub fn learn(&mut self, new: T) {
        let grid = new.grid();
        self.0 = Some(match self.0.take() {
            Some(known) if known.grid().to() + grid.step == grid.from => join(known, new),
            Some(known) if grid.to() + grid.step == known.grid().from => join(new, known),
            _ => new,
        });
    }

    /// drops the points from `at` on, which can still change
    pub fn forget(&mut self, at: i64) {
        let Some(known) = &self.0 else {
            return;
        };
        let grid = known.grid();
        let kept = (at - grid.from + grid.step - 1).div_euclid(grid.step);
        self.0 = match usize::try_from(kept) {
            Err(_) | Ok(0) => None,
            Ok(points) if points >= grid.points => return,
            Ok(points) => Some(cut(known, &Grid { points, ..grid })),
        };
    }

    /// what is known on `grid`, which nothing is missing of
    pub fn on(&mut self, grid: &Grid) -> T {
        let known = self.0.as_ref().expect("what was missing was learned");
        let asked = cut(known, grid);
        if known.grid().points > Self::LONGEST.max(grid.points) {
            self.0 = Some(asked.clone());
        }
        asked
    }
}

fn cut<T: Strip>(strip: &T, grid: &Grid) -> T {
    let first = ((grid.from - strip.grid().from) / grid.step) as usize;
    let mut part = strip.clone();
    for values in part.columns() {
        values.truncate(first + grid.points);
        values.drain(..first);
    }
    part.set_grid(grid);
    part
}

/// `later`, which starts where `strip` ends, put after it
fn join<T: Strip>(mut strip: T, mut later: T) -> T {
    let grid = strip.grid();
    let points = grid.points + later.grid().points;
    for (values, more) in strip.columns().into_iter().zip(later.columns()) {
        values.append(more);
    }
    strip.set_grid(&Grid { points, ..grid });
    strip
}

/// held while it is brought up to date, so that whoever asks meanwhile waits
/// for that and asks the store nothing
type Shared<T> = Arc<tokio::sync::Mutex<Tape<T>>>;

struct Kept<K, T> {
    key: K,
    since: Instant,
    tape: Shared<T>,
}

/// the tapes last asked for, the latest at the end
pub struct Tapes<K, T>(Mutex<Vec<Kept<K, T>>>);

impl<K, T> Default for Tapes<K, T> {
    fn default() -> Self {
        Self(Mutex::new(Vec::new()))
    }
}

impl<K: PartialEq, T> Tapes<K, T> {
    const MOST: usize = 16;

    pub fn of(&self, key: K) -> Shared<T> {
        let mut tapes = self.0.lock().unwrap();
        let kept = match tapes.iter().position(|kept| kept.key == key) {
            Some(at) => tapes.remove(at),
            None => Kept {
                key,
                since: Instant::now(),
                tape: Shared::default(),
            },
        };
        let tape = kept.tape.clone();
        tapes.push(kept);
        let old = tapes.len().saturating_sub(Self::MOST);
        tapes.drain(..old);
        tape
    }

    /// whether the tape of `key` is older than `most`. it counts as new from
    /// then on, so that who asks replaces it once, or tries to
    pub fn due(&self, key: &K, most: Duration) -> bool {
        let mut tapes = self.0.lock().unwrap();
        let kept = tapes.iter_mut().find(|kept| kept.key == *key);
        let Some(kept) = kept.filter(|kept| kept.since.elapsed() >= most) else {
            return false;
        };
        kept.since = Instant::now();
        true
    }

    pub fn replace(&self, key: &K, tape: Tape<T>) {
        let mut tapes = self.0.lock().unwrap();
        if let Some(kept) = tapes.iter_mut().find(|kept| kept.key == *key) {
            kept.tape = Arc::new(tokio::sync::Mutex::new(tape));
        }
    }

    /// drops the tapes that `stays` does not hold for, by their key and age
    pub fn retain(&self, stays: impl Fn(&K, Duration) -> bool) {
        let mut tapes = self.0.lock().unwrap();
        tapes.retain(|kept| stays(&kept.key, kept.since.elapsed()));
    }
}
