//! the routes under `GET /api/logs`, answered from this node's Loki: pages
//! that look back a window at a time, what a unit wrote around a line, and
//! which units write ([tail] is beside)

mod tail;

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use futures_util::future::try_join_all;
use tokio::time::Instant;

use super::{
    LOCAL, Live,
    logs::{self, Plan, counted_level},
    loki::{Direction, Entry, Failure, Loki, MOST},
    now,
    prometheus::{self, Labels},
};
use crate::web::{
    query::{LineId, LogAroundQuery, LogPageQuery, LogQuery, Order, Pattern, Pick, Refusal},
    source::Found,
    wire::{Hostname, Level, LogContext, LogLine, LogPage, LogSource, Ms},
};

pub const MS: i64 = 1_000_000;
const HOUR: i64 = 3_600_000 * MS;
const DAY: i64 = 24 * HOUR;
/// how far back logs go: Loki's retention
const HISTORY: i64 = 30 * DAY;
/// how long a page looks for lines before it answers with what it has
const PATIENCE: Duration = Duration::from_millis(1_500);
const WIDEST: i64 = 7 * DAY;
/// what a look that takes many answers begins with: the fleet writes about two
/// thousand lines in it
const FIRST_OF_MANY: i64 = 5 * 60_000 * MS;
/// a time this short that Loki cannot answer for is not worth splitting
const NARROWEST: i64 = 60_000 * MS;
pub const SOURCES_EVERY: Duration = Duration::from_secs(300);

pub type Kept = tokio::sync::Mutex<Option<(Instant, Arc<Vec<LogSource>>)>>;

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(_) => Self::Invalid(failure.to_string()),
            Failure::Slow(_) | Failure::Broken(_) => Self::Unavailable(failure.to_string()),
        }
    }
}

struct Stretch {
    /// in the order of the way it was read; backward, the lines of one moment
    /// from one stream are in the reverse of the order they were written in
    entries: Vec<Entry>,
    /// no line up to here is missing, epoch nanoseconds
    reached: i64,
}

/// the lines of `queries` in `[start, end)`: all of them, or the first `most`
/// of a query's `towards` where it looks and those of the others as far
async fn stretch(
    loki: &Loki,
    queries: &[String],
    (start, end): (i64, i64),
    towards: Direction,
    most: usize,
    limit: Duration,
) -> Result<Stretch, Failure> {
    let most = most.min(MOST);
    let asked = queries.iter().map(|logql| async move {
        let mut limit = most;
        loop {
            let entries = loki.range(logql, start, end, limit, towards).await?;
            let moments = entries.iter().map(|entry| entry.ns);
            let (oldest, newest) = (moments.clone().min(), moments.max());
            let (Some(oldest), Some(newest), true) = (oldest, newest, entries.len() >= limit)
            else {
                let all = match towards {
                    Direction::Backward => start,
                    Direction::Forward => end,
                };
                return Ok((entries, all));
            };
            // there may be more at the last moment, which is left for the
            // next stretch unless it is the only one
            let whole = newest > oldest;
            if whole || limit == MOST {
                let reached = match towards {
                    Direction::Backward => oldest + i64::from(whole),
                    Direction::Forward => newest + i64::from(!whole),
                };
                return Ok((entries, reached));
            }
            limit = MOST;
        }
    });
    let answers: Vec<(Vec<Entry>, i64)> =
        tokio::time::timeout(limit, try_join_all(asked))
            .await
            .map_err(|_| Failure::Slow(format!("no answer in {limit:?}")))??;
    let ends = answers.iter().map(|(_, reached)| *reached);
    let reached = match towards {
        Direction::Backward => ends.max().unwrap_or(start),
        Direction::Forward => ends.min().unwrap_or(end),
    };
    let mut entries: Vec<Entry> = answers
        .into_iter()
        .flat_map(|(entries, _)| entries)
        .filter(|entry| match towards {
            Direction::Backward => entry.ns >= reached,
            Direction::Forward => entry.ns < reached,
        })
        .collect();
    // a stable sort, so a stream's own order holds
    entries.sort_by(|a, b| {
        let backward = b.ns.cmp(&a.ns).then_with(|| a.labels.cmp(&b.labels));
        match towards {
            Direction::Backward => backward,
            Direction::Forward => backward.reverse(),
        }
    });
    Ok(Stretch { entries, reached })
}

/// the way through a time from one of its ends, in windows that grow while
/// they are answered for and shrink when one is too long for Loki
struct Walk<'a> {
    loki: &'a Loki,
    queries: Vec<String>,
    towards: Direction,
    /// what is left to read, epoch nanoseconds, the end left out
    start: i64,
    end: i64,
    window: i64,
}

impl<'a> Walk<'a> {
    fn new(loki: &'a Loki, plan: &Plan, towards: Direction, start: i64, end: i64) -> Self {
        Self {
            loki,
            queries: plan.lines(),
            towards,
            start,
            end,
            window: if plan.narrow { WIDEST } else { 6 * HOUR },
        }
    }

    fn done(&self) -> bool {
        self.start >= self.end
    }

    /// how far it got
    fn reached(&self) -> i64 {
        match self.towards {
            Direction::Backward => self.end,
            Direction::Forward => self.start,
        }
    }

    /// the next lines on the way, about `most` of them at the most. none, with
    /// a shorter window to try next, when Loki has no answer within `limit`
    async fn step(&mut self, most: usize, limit: Duration) -> Result<Vec<Entry>, Failure> {
        let over = match self.towards {
            Direction::Backward => ((self.end - self.window).max(self.start), self.end),
            Direction::Forward => (self.start, (self.start + self.window).min(self.end)),
        };
        match stretch(self.loki, &self.queries, over, self.towards, most, limit).await {
            Ok(Stretch { entries, reached }) => {
                match self.towards {
                    Direction::Backward => self.end = reached,
                    Direction::Forward => self.start = reached,
                }
                self.window = (self.window * 4).min(WIDEST);
                Ok(entries)
            }
            Err(Failure::Slow(_)) if self.window > NARROWEST => {
                self.window /= 6;
                Ok(Vec::new())
            }
            Err(failure) => Err(failure),
        }
    }
}

/// how many entries to ask for to be left with `lines`: some say nothing, or
/// turn out to be of another level, once they are read
fn enough_for(lines: usize) -> usize {
    lines + lines / 4 + 20
}

struct Look {
    /// in the order they were come by
    lines: Vec<(i64, LogLine)>,
    /// every line up to here was looked at
    reached: i64,
    /// why it stopped with neither enough lines nor the time looked through
    stopped: Option<String>,
}

/// walks until it has more than `limit` lines, the time is over or `patience`
/// is
async fn look(
    mut walk: Walk<'_>,
    plan: &Plan,
    limit: usize,
    patience: Duration,
) -> Result<Look, Failure> {
    let begun = Instant::now();
    let from = walk.reached();
    let mut lines = Vec::new();
    let mut stopped = None;
    // an answer with as many lines as it may have ends the rest of Loki's
    // search halfway, which Loki logs an error for now and then. one is no
    // matter, but a look that takes many answers has none of them that full
    let bulk = enough_for(limit + 1) > MOST;
    if bulk {
        walk.window = FIRST_OF_MANY;
    }
    // when it last got on
    let mut since = begun;
    while !walk.done() && lines.len() <= limit {
        let at = walk.reached();
        let spent = begun.elapsed();
        let left = patience.saturating_sub(spent);
        let wait = match at == from {
            // with nothing yet, each shorter window gets as long as all those
            // before it had, up to what one answer may take
            true => spent.max(PATIENCE).min(LOCAL.saturating_sub(spent)),
            false if left.is_zero() => {
                stopped = Some(format!("{} s were over", patience.as_secs_f32()));
                break;
            }
            // with something to show already, no wait outlasts the patience
            // by much
            false => left.min(since.elapsed().max(PATIENCE)) + PATIENCE / 3,
        };
        if wait.is_zero() {
            return Err(Failure::Slow(format!("nothing in {LOCAL:?}")));
        }
        let asked = Instant::now();
        let most = match bulk {
            true => MOST,
            false => enough_for(limit + 1 - lines.len()),
        };
        match walk.step(most, wait).await {
            Ok(entries) => {
                lines.extend(entries.iter().filter_map(|entry| {
                    let line = entry.log_line()?;
                    plan.wants(line.level).then_some((entry.ns, line))
                }));
                let searched = walk.reached().abs_diff(at);
                if searched > 0 {
                    since = Instant::now();
                    // no more than this window's pace leaves time for
                    let took = asked.elapsed().as_nanos().max(1) as f64;
                    let left = patience.saturating_sub(begun.elapsed()).as_nanos() as f64;
                    let affordable = (searched as f64 / took * left * 0.8) as i64;
                    walk.window = walk.window.min(affordable.max(HOUR));
                    if bulk && !entries.is_empty() {
                        let half_full = searched as f64 / entries.len() as f64 * (MOST / 2) as f64;
                        walk.window = walk.window.min((half_full as i64).max(1_000 * MS));
                    }
                }
            }
            Err(failure) if at == from => return Err(failure),
            Err(failure) => {
                log::warn!("a page of logs stops short: {failure}");
                stopped = Some(failure.to_string());
                break;
            }
        }
    }
    Ok(Look {
        lines,
        reached: walk.reached(),
        stopped,
    })
}

/// the page of at most `limit` lines a look back holds. it ends between two
/// moments, never within one, as only then the next page follows on whatever
/// order Loki gives the lines of a moment in; a moment with more lines than
/// `limit` is a page of its own
fn page(look: Look, floor: i64, limit: usize) -> LogPage {
    let Look {
        mut lines, reached, ..
    } = look;
    let (cut, before) = match lines.get(limit).map(|(ns, _)| *ns) {
        Some(over) => {
            let whole = lines.partition_point(|(ns, _)| *ns > over);
            match whole {
                0 => (lines.partition_point(|(ns, _)| *ns >= over), over),
                whole => (whole, lines[whole - 1].0),
            }
        }
        None => (lines.len(), reached),
    };
    lines.truncate(cut);
    LogPage {
        lines: lines.into_iter().map(|(_, line)| line).collect(),
        before: (before > floor).then(|| before.to_string()),
        searched_to: Ms(before.div_euclid(MS)),
    }
}

/// the first `limit` lines a look ahead holds, newest first
fn page_ahead(look: Look, limit: usize) -> LogPage {
    let Look {
        mut lines, reached, ..
    } = look;
    let more = lines.len() > limit;
    lines.truncate(limit);
    let last = lines.last().filter(|_| more).map(|(ns, _)| *ns);
    LogPage {
        lines: lines.into_iter().rev().map(|(_, line)| line).collect(),
        before: None,
        searched_to: Ms(last.unwrap_or(reached).div_euclid(MS)),
    }
}

/// the end of what there is to read now: past it nothing was written yet, but
/// for clocks that run ahead
fn upto() -> i64 {
    now() * MS + 60_000 * MS
}

/// what there is to read of a time, epoch nanoseconds
fn reach(from: Option<Ms>, to: Option<Ms>) -> (i64, i64) {
    let floor = (now() * MS - HISTORY).max(from.map_or(0, |from| from.0 * MS));
    (floor, to.map_or_else(upto, |to| (to.0 * MS).min(upto())))
}

impl Live {
    /// the lines a query wants, checked against the registry, and its regular
    /// expressions by Loki, which reads fewer than the regex crate does
    pub(super) async fn plan(&self, query: &LogQuery) -> Result<Plan, Refusal> {
        for term in &query.q.0 {
            let Pattern::Regex(pattern) = &term.pattern else {
                continue;
            };
            let asked = [("query", logs::read_expression(pattern))];
            let answer = tokio::time::timeout(PATIENCE, self.loki.get("query", &asked)).await;
            // what else is wrong with Loki, the question itself comes across
            if let Ok(Err(Failure::Refused(reason))) = answer {
                let reason = reason.rsplit("error parsing regexp: ").next();
                return Err(Refusal::Invalid(format!(
                    "/{pattern}/ is not a regular expression loki can read: {}",
                    reason.unwrap_or_default()
                )));
            }
        }
        logs::plan(&self.registry, query)
    }

    pub async fn logs(&self, query: &LogPageQuery) -> Result<LogPage, Refusal> {
        let plan = self.plan(&query.lines).await?;
        let limit = query.limit.clamp(1, LogPageQuery::MAX_LIMIT);
        let (floor, mut end) = reach(query.from, query.to);
        if query.order == Order::Oldest {
            let ahead = Walk::new(&self.loki, &plan, Direction::Forward, floor, end);
            let ahead = look(ahead, &plan, limit, PATIENCE).await?;
            return Ok(page_ahead(ahead, limit));
        }
        if let Some(before) = &query.before {
            let before: i64 = before
                .parse()
                .map_err(|_| Refusal::Invalid(format!("`before` is not a page's: {before}")))?;
            end = end.min(before);
        }
        let back = Walk::new(&self.loki, &plan, Direction::Backward, floor, end);
        let back = look(back, &plan, limit, PATIENCE).await?;
        Ok(page(back, floor, limit))
    }

    pub async fn find(
        &self,
        query: &LogQuery,
        (from, to): (Option<Ms>, Option<Ms>),
        order: Order,
        most: usize,
        patience: Duration,
    ) -> Result<Found, Refusal> {
        let plan = self.plan(query).await?;
        let (floor, end) = reach(from, to);
        let (towards, last) = match order {
            Order::Newest => (Direction::Backward, floor),
            Order::Oldest => (Direction::Forward, end),
        };
        let walk = Walk::new(&self.loki, &plan, towards, floor, end);
        let look = look(walk, &plan, most, patience).await?;
        let found = Found {
            lines: look.lines.into_iter().map(|(_, line)| line).collect(),
            reached: Ms(look.reached.div_euclid(MS)),
            more: look.reached != last,
            stopped: look.stopped,
        };
        Ok(found.cut_at(most))
    }

    pub async fn logs_around(&self, query: &LogAroundQuery) -> Result<LogContext, Refusal> {
        let id = LineId::parse(&query.id)?;
        let n = query.n.clamp(1, LogAroundQuery::MAX_N);
        let plan = logs::plan(
            &self.registry,
            &LogQuery {
                machine: Pick::one(&query.machine.0),
                unit: Pick::one(&query.unit),
                ..LogQuery::default()
            },
        )?;
        let missing = || Refusal::Missing(format!("no line {id} of {}", query.unit));

        let (queries, moment) = (plan.lines(), (id.ns, id.ns + 1));
        let backward = Direction::Backward;
        let moment = stretch(&self.loki, &queries, moment, backward, MOST, LOCAL).await?;
        let at = moment
            .entries
            .iter()
            .position(|entry| entry.id() == id)
            .ok_or_else(missing)?;
        let line = moment.entries[at].log_line().ok_or_else(missing)?;
        let read = |entries: &[Entry]| -> Vec<LogLine> {
            entries
                .iter()
                .filter_map(|entry| entry.log_line())
                .collect()
        };

        let floor = now() * MS - HISTORY;
        let back = Walk::new(&self.loki, &plan, backward, floor, id.ns);
        let ahead = Walk::new(&self.loki, &plan, Direction::Forward, id.ns + 1, upto());
        let (before, after) = tokio::try_join!(
            look(back, &plan, n, PATIENCE),
            look(ahead, &plan, n, PATIENCE)
        )?;
        let mut older = read(&moment.entries[at + 1..]);
        older.extend(before.lines.into_iter().map(|(_, line)| line));
        older.truncate(n);
        let mut newer = page_ahead(after, n).lines;
        newer.extend(read(&moment.entries[..at]));
        newer.drain(..newer.len().saturating_sub(n));
        Ok(LogContext { newer, line, older })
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
