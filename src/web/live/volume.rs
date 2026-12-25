//! `GET /api/logs/volume`: how many lines there are over time, by level

use futures_util::future::try_join_all;

use super::{
    Live,
    feed::{MS, WIDEST},
    logs::{self, Plan, counted_level},
    loki::Failure,
    now, prometheus,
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

impl Live {
    /// counts lines by level over each of the buckets, asking only for those
    /// it did not count before or that can still change
    pub async fn log_volume(&self, query: &LogVolumeQuery) -> Result<LogVolume, Refusal> {
        let plan = logs::plan(&self.registry, &query.lines)?;
        let grid = query.buckets(now())?;
        let tape = self.volumes.of((query.lines.clone(), grid.step));
        let mut tape = tape.lock().await;
        tape.forget(now() - LATE - grid.step);
        for part in tape.missing(&grid) {
            tape.learn(self.count(&plan, &part).await?);
        }
        Ok(tape.on(&grid))
    }

    /// keeps the volume of every line at hand, over every range a browser
    /// can name
    pub async fn count_all(&self) {
        for range in Range::ALL {
            let query = LogVolumeQuery {
                lines: LogQuery::default(),
                window: Window::Last(range),
            };
            if let Err(refusal) = self.log_volume(&query).await {
                log::warn!("the volume of the logs stays as it was: {refusal:?}");
            }
        }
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

        // a long time is counted a week at a time, as one query for all of it
        // could outlast Loki's patience
        let week = (WIDEST / MS / step).max(1) as usize;
        for first in (0..buckets).step_by(week) {
            let last = (first + week).min(buckets) - 1;
            let count = |logql: String| async move {
                let end_of = |bucket: usize| (from + step * (bucket as i64 + 1)) * MS - 1;
                let body = self
                    .loki
                    .get(
                        "query_range",
                        &[
                            ("query", logql),
                            ("start", end_of(first).to_string()),
                            ("end", end_of(last).to_string()),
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
