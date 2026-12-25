//! `GET /api/logs/volume`: how many lines there are over time, by level

use std::time::Duration;

use futures_util::future::try_join_all;

use super::{
    Live,
    feed::MS,
    logs::{Plan, counted_level},
    loki::Failure,
    now, prometheus,
    tape::Tape,
};
use crate::web::{
    grid::Grid,
    query::{LogQuery, LogVolumeQuery, Range, Refusal, Window},
    wire::{Level, LogVolume, Ms},
};

/// up to buckets this long, those of a day, a volume counts the levels lines
/// name themselves. counting longer times that way takes too long
const CLOSE: i64 = 900_000;
/// a bucket still gains lines this long after it ends, from machines that
/// send theirs late
const LATE: i64 = 5 * 60_000;
/// the longest time counted at once: one query for all of it could outlast
/// Loki's patience, and what was counted before one that does stays known
const AT_ONCE: i64 = 2 * 24 * 3_600_000;

/// how long the counts at `step` stand before they are made again, for the
/// lines a machine that was cut off sends once it is back, however late. a
/// month of them takes Loki half a minute, a day less than a second
fn stand(step: i64) -> Duration {
    Duration::from_millis(step.clamp(CLOSE, 3_600_000) as u64)
}

impl Live {
    /// counts lines by level over each of the buckets, asking only for those
    /// it did not count before or that can still change
    pub async fn log_volume(&self, query: &LogVolumeQuery) -> Result<LogVolume, Refusal> {
        let plan = self.plan(&query.lines).await?;
        let grid = query.buckets(now())?;
        let key = (query.lines.clone(), query.window.moves_on(), grid.step);
        let tape = self.volumes.of(key);
        let mut tape = tape.lock().await;
        tape.forget(now() - LATE - grid.step);
        self.bring_up(&mut tape, &plan, &grid).await?;
        Ok(tape.on(&grid))
    }

    async fn bring_up(
        &self,
        tape: &mut Tape<LogVolume>,
        plan: &Plan,
        grid: &Grid,
    ) -> Result<(), Failure> {
        for part in tape.missing(grid, (AT_ONCE / grid.step).max(1) as usize) {
            tape.learn(self.count(plan, &part).await?);
        }
        Ok(())
    }

    /// keeps the volume of every line at hand, over every range a browser
    /// can name, and drops the others that no longer [stand]
    pub async fn count_all(&self) {
        let mut steps = Vec::new();
        for range in Range::ALL {
            let query = LogVolumeQuery {
                lines: LogQuery::default(),
                window: Window::Last(range),
            };
            steps.extend(query.buckets(now()).map(|grid| grid.step));
            if let Err(refusal) = self.count_ahead(&query).await {
                log::warn!("the volume of the logs stays as it was: {refusal:?}");
            }
        }
        self.volumes.retain(|(lines, moves_on, step), age| {
            let everything = *moves_on && *lines == LogQuery::default();
            age < stand(*step) || (everything && steps.contains(step))
        });
    }

    async fn count_ahead(&self, query: &LogVolumeQuery) -> Result<(), Refusal> {
        let grid = query.buckets(now())?;
        let key = (query.lines.clone(), query.window.moves_on(), grid.step);
        if !self.volumes.due(&key, stand(grid.step)) {
            self.log_volume(query).await?;
            return Ok(());
        }
        // beside the one kept, which readers go on with meanwhile
        let plan = self.plan(&query.lines).await?;
        let mut tape = Tape::default();
        self.bring_up(&mut tape, &plan, &grid).await?;
        self.volumes.replace(&key, tape);
        Ok(())
    }

    /// up to a day a line counts at the level it names itself, as a page
    /// shows it, but for the rare forms that hold no word for it; over longer
    /// times a line from the journal counts at the level it was filed at
    async fn count(&self, plan: &Plan, grid: &Grid) -> Result<LogVolume, Failure> {
        let (from, step, buckets) = (grid.from, grid.step, grid.points);
        let mut volume = LogVolume {
            from: Ms(from),
            step_ms: step,
            error: vec![0; buckets],
            warn: vec![0; buckets],
            other: vec![0; buckets],
        };
        let window = format!("{}s", step / 1_000);
        let (filed, written) = match step <= CLOSE {
            true => (
                plan.count_filed("level", &window),
                plan.count_written("word", &window),
            ),
            false => (
                plan.count_filed("level, detected_level", &window),
                Vec::new(),
            ),
        };

        let count = |logql: String| async move {
            let end_of = |bucket: usize| (from + step * (bucket as i64 + 1)) * MS - 1;
            let body = self
                .loki
                .get(
                    "query_range",
                    &[
                        ("query", logql),
                        ("start", end_of(0).to_string()),
                        ("end", end_of(buckets - 1).to_string()),
                        ("step", (step / 1_000).to_string()),
                    ],
                )
                .await?;
            prometheus::matrix(&body).map_err(Failure::Broken)
        };
        let (filed, written) = tokio::try_join!(
            try_join_all(filed.iter().cloned().map(count)),
            try_join_all(written.iter().cloned().map(count)),
        )?;
        // each point is at its bucket's end
        let bucket = |t: i64| usize::try_from((t - from + step / 2).div_euclid(step) - 1).ok();
        for range in filed.into_iter().flatten() {
            let level = counted_level(&range.labels);
            if !plan.wants(level) {
                continue;
            }
            for (t, count) in range.points {
                let Some(at) = bucket(t).filter(|at| *at < buckets) else {
                    continue;
                };
                *slot(&mut volume, level, at) += count.unwrap_or(0.0) as u32;
            }
        }
        for range in written.into_iter().flatten() {
            let level = counted_level(&range.labels);
            if level > Level::Warn {
                continue;
            }
            for (t, count) in range.points {
                let Some(at) = bucket(t).filter(|at| *at < buckets) else {
                    continue;
                };
                let count = count.unwrap_or(0.0) as u32;
                *slot(&mut volume, level, at) += count;
                volume.other[at] = volume.other[at].saturating_sub(count);
            }
        }
        if plan.level.is_some_and(|least| least <= Level::Warn) {
            volume.other.fill(0);
        }
        if plan.level == Some(Level::Error) {
            volume.warn.fill(0);
        }
        Ok(volume)
    }
}

fn slot(volume: &mut LogVolume, level: Level, at: usize) -> &mut u32 {
    match level {
        Level::Error => &mut volume.error[at],
        Level::Warn => &mut volume.warn[at],
        Level::Info | Level::Debug => &mut volume.other[at],
    }
}
