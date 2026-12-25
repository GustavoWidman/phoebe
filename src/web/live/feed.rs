//! the routes under `GET /api/logs`, answered from this node's Loki: pages
//! that look back a window at a time, what a unit wrote around a line, how
//! many lines there are over time, and which units write ([tail] is beside)

mod tail;

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::future::try_join_all;

use super::{
    Live,
    logs::{self, Plan, counted_level},
    loki::{Direction, Entry, Failure, Loki, MOST},
    now,
    prometheus::{self, Labels},
};
use crate::web::{
    query::{LineId, LogAroundQuery, LogPageQuery, LogQuery, LogVolumeQuery, Pick, Refusal},
    wire::{Hostname, Level, LogContext, LogLine, LogPage, LogSource, LogVolume, Ms},
};

const MS: i64 = 1_000_000;
const HOUR: i64 = 3_600_000 * MS;
const DAY: i64 = 24 * HOUR;
/// how far back logs go: Loki's retention
const HISTORY: i64 = 30 * DAY;
/// how long a page looks for lines before it answers with what it has
const PATIENCE: Duration = Duration::from_millis(1_500);
/// the longest time asked for at once
const WIDEST: i64 = 7 * DAY;
/// a time this short that Loki cannot answer for is not worth splitting
const NARROWEST: i64 = 60_000 * MS;
/// up to here a volume counts the levels lines name themselves; over longer
/// times that takes too long, and it counts the ones they are filed at
const CLOSE_COUNT: i64 = 25 * 3_600_000;
/// how old the list of sources gets
pub const SOURCES_EVERY: Duration = Duration::from_secs(300);

/// the list of sources, and when it was counted
pub type Kept = tokio::sync::Mutex<Option<(Instant, Arc<Vec<LogSource>>)>>;

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(_) => Self::Invalid(failure.to_string()),
            Failure::Slow(_) | Failure::Broken(_) => Self::Unavailable(failure.to_string()),
        }
    }
}

/// a stretch of time read whole
struct Stretch {
    /// newest first; lines of one moment from one stream in the reverse of
    /// the order they were written in
    entries: Vec<Entry>,
    /// no line from here on is missing, epoch nanoseconds
    from: i64,
}

/// the lines of `queries` in `[start, end)`: all of them, or the newest
/// `most` of a query's and those of the others as far back
async fn stretch(
    loki: &Loki,
    queries: &[String],
    start: i64,
    end: i64,
    most: usize,
) -> Result<Stretch, Failure> {
    let most = most.min(MOST);
    let asked = queries.iter().map(|logql| async move {
        let mut limit = most;
        loop {
            let entries = loki
                .range(logql, start, end, limit, Direction::Backward)
                .await?;
            if entries.len() < limit {
                return Ok((entries, start));
            }
            // there may be more at the oldest moment, which is left for the
            // next stretch unless it is the only one
            let oldest = entries.iter().map(|entry| entry.ns).min().unwrap_or(start);
            let newest = entries.iter().map(|entry| entry.ns).max().unwrap_or(start);
            if newest > oldest {
                return Ok((entries, oldest + 1));
            }
            if limit == MOST {
                return Ok((entries, oldest));
            }
            limit = MOST;
        }
    });
    let answers: Vec<(Vec<Entry>, i64)> = try_join_all(asked).await?;
    let from = answers.iter().map(|(_, from)| *from).max().unwrap_or(start);
    let mut entries: Vec<Entry> = answers
        .into_iter()
        .flat_map(|(entries, _)| entries)
        .filter(|entry| entry.ns >= from)
        .collect();
    // a stable sort, so a stream's own order holds
    entries.sort_by(|a, b| b.ns.cmp(&a.ns).then_with(|| a.labels.cmp(&b.labels)));
    Ok(Stretch { entries, from })
}

/// the lines of a page and where the next one starts
struct Look {
    lines: Vec<(i64, LogLine)>,
    /// every line from here on was looked at
    from: i64,
}

/// looks back from `end` for more than `limit` lines, in windows that grow
/// while they hold too little, until `floor` or until it has taken `patience`
async fn look_back(
    loki: &Loki,
    plan: &Plan,
    floor: i64,
    end: i64,
    limit: usize,
    patience: Duration,
) -> Result<Look, Failure> {
    let queries = plan.lines();
    let begun = Instant::now();
    let mut look = Look {
        lines: Vec::new(),
        from: end,
    };
    let mut window = if plan.narrow { WIDEST } else { 6 * HOUR };
    while look.from > floor && look.lines.len() <= limit {
        let left = patience.saturating_sub(begun.elapsed());
        if look.from < end && left.is_zero() {
            break;
        }
        let start = (look.from - window).max(floor);
        // some lines are left out once they are read
        let wanted = limit + 1 - look.lines.len();
        let asked = Instant::now();
        let answer = stretch(loki, &queries, start, look.from, wanted + wanted / 4 + 20);
        let answer = match look.from < end {
            // with something to show already, no wait outlasts the patience
            // by much
            true => match tokio::time::timeout(left + PATIENCE / 3, answer).await {
                Ok(answer) => answer,
                Err(_) => break,
            },
            false => answer.await,
        };
        match answer {
            Ok(found) => {
                let searched = look.from - found.from;
                look.from = found.from;
                look.lines.extend(found.entries.iter().filter_map(|entry| {
                    let line = entry.log_line(plan.raw)?;
                    plan.wants(line.level).then_some((entry.ns, line))
                }));
                // no more than the last window's pace leaves time for
                let took = asked.elapsed().as_nanos().max(1) as f64;
                let left = patience.saturating_sub(begun.elapsed()).as_nanos() as f64;
                let affordable = (searched as f64 / took * left * 0.8) as i64;
                window = (window * 4).min(WIDEST).min(affordable.max(HOUR));
            }
            Err(Failure::Slow(_)) if window > NARROWEST => window /= 6,
            Err(failure) if look.from == end => return Err(failure),
            Err(failure) => {
                log::warn!("a page of logs stops short: {failure}");
                break;
            }
        }
    }
    Ok(look)
}

/// the page of at most `limit` lines a look holds. it ends between two
/// moments, never within one, as only then the next page follows on whatever
/// order Loki gives the lines of a moment in; a moment with more lines than
/// `limit` is a page of its own
fn page(look: Look, floor: i64, limit: usize) -> LogPage {
    let Look { mut lines, from } = look;
    let (cut, before) = match lines.get(limit).map(|(ns, _)| *ns) {
        Some(over) => {
            let whole = lines.partition_point(|(ns, _)| *ns > over);
            match whole {
                0 => (lines.partition_point(|(ns, _)| *ns >= over), over),
                whole => (whole, lines[whole - 1].0),
            }
        }
        None => (lines.len(), from),
    };
    lines.truncate(cut);
    LogPage {
        lines: lines.into_iter().map(|(_, line)| line).collect(),
        before: (before > floor).then(|| before.to_string()),
        searched_to: Ms(before.div_euclid(MS)),
    }
}

/// the lines of `queries` from `start` on, oldest moment first, as many
/// whole moments as hold `most` lines or up to `end`, and the moment they
/// were read up to, that one left out
async fn look_ahead(
    loki: &Loki,
    queries: &[String],
    start: i64,
    end: i64,
    most: usize,
) -> Result<(Vec<Entry>, i64), Failure> {
    let asked = queries.iter().map(|logql| async move {
        let entries = loki
            .range(logql, start, end, most, Direction::Forward)
            .await?;
        // up to and with the moment it stopped at
        let reached = match entries.len() < most {
            true => end,
            false => entries
                .iter()
                .map(|entry| entry.ns + 1)
                .max()
                .unwrap_or(end),
        };
        Ok::<_, Failure>(reached)
    });
    let reached = try_join_all(asked).await?.into_iter().min().unwrap_or(end);
    // read again going backward, the one way that keeps a moment's order
    let mut to = reached;
    let mut entries = Vec::new();
    while to > start {
        let found = stretch(loki, queries, start, to, MOST).await?;
        entries.extend(found.entries);
        to = found.from;
    }
    entries.reverse();
    Ok((entries, reached))
}

/// the end of what there is to read now: past it nothing was written yet, but
/// for clocks that run ahead
fn upto() -> i64 {
    now() * MS + 60_000 * MS
}

impl Live {
    pub async fn logs(&self, query: &LogPageQuery) -> Result<LogPage, Refusal> {
        let plan = logs::plan(&self.registry, &query.lines)?;
        let limit = query.limit.clamp(1, LogPageQuery::MAX_LIMIT);
        let floor = (now() * MS - HISTORY).max(query.from.map_or(0, |from| from.0 * MS));
        let mut end = query.to.map_or_else(upto, |to| (to.0 * MS).min(upto()));
        if let Some(before) = &query.before {
            let before: i64 = before
                .parse()
                .map_err(|_| Refusal::Invalid(format!("`before` is not a page's: {before}")))?;
            end = end.min(before);
        }
        let look = look_back(&self.loki, &plan, floor, end, limit, PATIENCE).await?;
        Ok(page(look, floor, limit))
    }

    pub async fn logs_around(&self, query: &LogAroundQuery) -> Result<LogContext, Refusal> {
        let id = LineId::parse(&query.id)?;
        let n = query.n.clamp(1, LogAroundQuery::MAX_N);
        let plan = logs::plan(
            &self.registry,
            &LogQuery {
                machine: Pick::one(&query.machine.0),
                unit: Pick::one(&query.unit),
                raw: query.raw,
                ..LogQuery::default()
            },
        )?;
        let missing = || Refusal::Missing(format!("no line {id} of {}", query.unit));

        let moment = stretch(&self.loki, &plan.lines(), id.ns, id.ns + 1, MOST).await?;
        let at = moment
            .entries
            .iter()
            .position(|entry| entry.id() == id)
            .ok_or_else(missing)?;
        let line = moment.entries[at].log_line(query.raw).ok_or_else(missing)?;
        let read = |entries: &[Entry]| -> Vec<LogLine> {
            entries
                .iter()
                .filter_map(|entry| entry.log_line(query.raw))
                .collect()
        };

        let floor = now() * MS - HISTORY;
        let (before, after) = tokio::join!(
            look_back(&self.loki, &plan, floor, id.ns, n, PATIENCE),
            self.newer(&plan, id.ns + 1, n),
        );
        let mut older = read(&moment.entries[at + 1..]);
        older.extend(before?.lines.into_iter().map(|(_, line)| line));
        older.truncate(n);
        let mut newer = after?;
        newer.extend(read(&moment.entries[..at]));
        newer.drain(..newer.len().saturating_sub(n));
        Ok(LogContext { newer, line, older })
    }

    /// at least the `n` lines that follow `start`, if there are as many,
    /// newest first
    async fn newer(&self, plan: &Plan, start: i64, n: usize) -> Result<Vec<LogLine>, Failure> {
        let begun = Instant::now();
        let queries = plan.every_level();
        let mut lines: Vec<LogLine> = Vec::new();
        let (mut from, end) = (start, upto());
        let mut window = DAY;
        while from < end && lines.len() < n && begun.elapsed() < PATIENCE {
            let to = (from + window).min(end);
            let (entries, reached) =
                look_ahead(&self.loki, &queries, from, to, n + n / 4 + 20).await?;
            lines.extend(entries.iter().filter_map(|entry| entry.log_line(plan.raw)));
            from = reached;
            window = WIDEST;
        }
        lines.reverse();
        Ok(lines)
    }

    /// counts lines by level over each of the buckets. up to a day a line
    /// counts at the level it names itself, as a page shows it, but for the
    /// rare forms that hold no word for it; over longer times that takes too
    /// long, and a line from the journal counts at the level it was filed at
    pub async fn log_volume(&self, query: &LogVolumeQuery) -> Result<LogVolume, Refusal> {
        let plan = logs::plan(&self.registry, &query.lines)?;
        let (from, step, buckets) = query.buckets()?;
        let mut volume = LogVolume {
            from: Ms(from),
            step_ms: step,
            error: vec![0; buckets],
            warn: vec![0; buckets],
            other: vec![0; buckets],
        };
        let window = format!("{}s", step / 1_000);
        let close = step * buckets as i64 <= CLOSE_COUNT;
        let (filed, written) = match close {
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

    /// the kept list, counted now when there is none yet
    pub async fn log_sources(&self) -> Result<Arc<Vec<LogSource>>, Refusal> {
        let mut kept = self.sources.lock().await;
        if let Some((_, sources)) = &*kept {
            return Ok(sources.clone());
        }
        let sources = Arc::new(self.count_sources().await?);
        *kept = Some((Instant::now(), sources.clone()));
        Ok(sources)
    }

    /// counts the sources again every [SOURCES_EVERY]
    pub async fn keep_sources(self: Arc<Self>) {
        loop {
            match self.count_sources().await {
                Ok(sources) => {
                    *self.sources.lock().await = Some((Instant::now(), Arc::new(sources)));
                }
                Err(failure) => log::warn!("the log sources stay as they were: {failure}"),
            }
            tokio::time::sleep(SOURCES_EVERY).await;
        }
    }

    async fn count_sources(&self) -> Result<Vec<LogSource>, Failure> {
        let plan = logs::plan(&self.registry, &LogQuery::default())
            .expect("a query that names nothing names nothing unknown");
        let count = |logql: String| async move {
            let body = self.loki.get("query", &[("query", logql)]).await?;
            prometheus::vector(&body).map_err(Failure::Broken)
        };
        let (filed, written) = tokio::try_join!(
            try_join_all(
                plan.count_filed("machine, unit, file, level", "24h")
                    .into_iter()
                    .map(count)
            ),
            try_join_all(
                plan.count_written("machine, unit, file, word", "24h")
                    .into_iter()
                    .map(count)
            ),
        )?;
        let key = |labels: &Labels| {
            let unit = labels.get("unit").or_else(|| labels.get("file"));
            (
                labels.get("machine").cloned().unwrap_or_default(),
                unit.cloned().unwrap_or_else(|| "unknown".to_owned()),
            )
        };
        let mut counts: BTreeMap<(String, String), (u64, u64)> = BTreeMap::new();
        for sample in filed.into_iter().flatten() {
            let (lines, errors) = counts.entry(key(&sample.labels)).or_default();
            *lines += sample.value as u64;
            if counted_level(&sample.labels) == Level::Error {
                *errors += sample.value as u64;
            }
        }
        for sample in written.into_iter().flatten() {
            if counted_level(&sample.labels) == Level::Error {
                counts.entry(key(&sample.labels)).or_default().1 += sample.value as u64;
            }
        }
        let mut sources: Vec<LogSource> = counts
            .into_iter()
            .map(|((machine, unit), (lines, errors))| {
                let machine = Hostname(machine);
                LogSource {
                    service: logs::service_of(&self.registry, &machine, &unit),
                    machine,
                    unit,
                    lines,
                    errors,
                }
            })
            .collect();
        sources.sort_by(|a, b| (&a.machine, b.lines, &a.unit).cmp(&(&b.machine, a.lines, &b.unit)));
        Ok(sources)
    }
}

fn slot(volume: &mut LogVolume, level: Level, at: usize) -> &mut u32 {
    match level {
        Level::Error => &mut volume.error[at],
        Level::Warn => &mut volume.warn[at],
        Level::Info | Level::Debug => &mut volume.other[at],
    }
}
