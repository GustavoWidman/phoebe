//! the real fleet, as this node's Prometheus, Loki and Alertmanager hold
//! it. a task asks for what moves at every scrape and publishes it to every
//! open stream ([snapshot], [since]); two more ask in the background for
//! since when each state holds and for the last day of everything
//! ([trends]). every other route asks the stores when a browser does. each
//! answer is parsed where it arrives ([prometheus], [loki],
//! [alertmanager]), and every PromQL is in [promql]

pub mod alertmanager;
pub mod alerts;
pub mod charts;
pub mod hook;
pub mod logs;
pub mod loki;
pub mod prometheus;
pub mod promql;
pub mod read;
pub mod registry;
pub mod since;
pub mod snapshot;
pub mod trends;

#[cfg(test)]
mod test;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use futures_util::{
    Stream, StreamExt,
    future::{join_all, try_join_all},
};
use log::{debug, warn};
use tokio::sync::watch;

use self::{
    alertmanager::{Alertmanager, ClusterAlert},
    alerts::{NoticeLine, Seen, Sources},
    loki::{Direction, Loki},
    prometheus::Prometheus,
    promql::Named,
    registry::Registry,
    snapshot::{Answers, Memory, Tick},
};
use super::{
    feed::Feed,
    grid::{Grid, SCRAPE},
    query::{ChartsQuery, LogPageQuery, LogQuery, Refusal, Window},
    wire::*,
};

/// how often the fleet is published: every scrape
const TICK: Duration = Duration::from_secs(15);
/// how long a tick waits for an answer, before the last one stands in
const QUICK: Duration = Duration::from_secs(5);
/// how long the background's walks over everything kept may take
const PATIENT: Duration = Duration::from_secs(90);
/// how often the background asks since when a state holds, if a tick could
/// not tell and asking again just now did not either
const HISTORY: Duration = Duration::from_secs(600);
/// how often the trends are built
const TRENDS: Duration = Duration::from_secs(300);
/// how long a request waits for the first trends
const FIRST_TRENDS: Duration = Duration::from_secs(10);
/// how many charts are kept
const CHARTS: usize = 32;
/// how long what a store last said of the alerts stands in for an answer
/// that did not come
const KEEP: i64 = 60_000;
/// how long this node's own stores may take to answer
const LOCAL: Duration = Duration::from_secs(10);
/// how long another node's Prometheus may take, before it is left out of
/// who sees an alert
const PEER: Duration = Duration::from_secs(2);
const DAY: i64 = 24 * 3_600_000;
/// how far back logs go: Loki's retention
const LOG_HISTORY: i64 = 30 * DAY;
/// a tail sends at most this many lines at once, the newest
const TAIL_BATCH: usize = 500;

pub struct Live {
    registry: Registry,
    prometheus: Prometheus,
    /// the same Prometheus, for what takes long
    patient: Prometheus,
    alertmanager: Alertmanager,
    loki: Loki,
    /// every node's Prometheus, this one's included, in registry order
    peers: Vec<(Hostname, Prometheus)>,
    feed: Arc<Feed>,
    /// what the ticks know so far
    known: Mutex<Known>,
    trends: watch::Sender<Option<Arc<Trends>>>,
    /// the charts last asked for, latest last. a chart holds until its grid
    /// moves on, which over a month is hours
    charts: Mutex<Vec<(Grid, Arc<Charts>)>>,
    /// the summary of every alert seen firing, or found in a notice line,
    /// for when it has resolved and only its labels are left
    summaries: Mutex<HashMap<AlertId, String>>,
    /// the alerts whose notices were looked for, so each is only once
    recalled: Mutex<BTreeSet<AlertId>>,
    said: Mutex<Said>,
}

#[derive(Default)]
struct Known {
    answers: Answers,
    /// the answers to [Named::HISTORY]
    history: Answers,
    memory: Memory,
}

impl Known {
    fn snapshot(&mut self, registry: &Registry, now: i64, alerts: Vec<Alert>) -> Snapshot {
        let tick = Tick {
            registry,
            now,
            answers: &self.answers,
            history: &self.history,
        };
        snapshot::build(&tick, &mut self.memory, alerts)
    }
}

/// what the stores last said of the alerts, and when
#[derive(Default)]
struct Said {
    firing: Option<(i64, Vec<ClusterAlert>)>,
    /// by node and by the range asked about
    seen: BTreeMap<(Hostname, i64), (i64, Seen)>,
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock is past 1970")
        .as_millis() as i64
}

fn unavailable(error: eyre::Report) -> Refusal {
    Refusal::Unavailable(format!("{error:#}"))
}

impl Live {
    pub fn new(registry: Registry) -> Arc<Self> {
        let me = &registry.machine;
        let ports = registry.ports;
        let prometheus = Prometheus::new(registry.url(me, ports.prometheus), LOCAL);
        let patient = Prometheus::new(registry.url(me, ports.prometheus), PATIENT);
        let alertmanager = Alertmanager::new(registry.url(me, ports.alertmanager), LOCAL);
        let loki = Loki::new(
            format!("{}:{}", registry.machines[me].address, ports.loki),
            LOCAL,
        );
        let peers = registry
            .nodes
            .iter()
            .map(|node| {
                (
                    node.clone(),
                    Prometheus::new(registry.url(node, ports.prometheus), PEER),
                )
            })
            .collect();
        let mut known = Known::default();
        let empty = known.snapshot(&registry, now(), Vec::new());
        Arc::new(Self {
            prometheus,
            patient,
            alertmanager,
            loki,
            peers,
            feed: Feed::new(empty),
            known: Mutex::new(known),
            trends: watch::Sender::new(None),
            charts: Mutex::new(Vec::new()),
            summaries: Mutex::new(HashMap::new()),
            recalled: Mutex::new(BTreeSet::new()),
            said: Mutex::new(Said::default()),
            registry,
        })
    }

    /// publishes the fleet as it is now, before anyone can read it, then at
    /// every tick after
    pub async fn run(self: &Arc<Self>) {
        self.tick().await;
        let live = self.clone();
        tokio::spawn(async move {
            let mut ticks = tokio::time::interval(TICK);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticks.tick().await;
            loop {
                ticks.tick().await;
                live.tick().await;
            }
        });
        tokio::spawn(self.clone().look_back());
        tokio::spawn(self.clone().follow_trends());
    }

    async fn tick(&self) {
        let started = Instant::now();
        let now = now();
        let asked = Named::TICK.map(|series| async move {
            let promql = series.promql(&self.registry, "", 60);
            let answer = tokio::time::timeout(QUICK, self.prometheus.query(&promql)).await;
            match answer {
                Ok(Ok(samples)) => return Some((series, samples)),
                Ok(Err(error)) => warn!("{} did not answer: {error:#}", series.name()),
                Err(_) => warn!("{} did not answer in {QUICK:?}", series.name()),
            }
            None
        });
        let (answers, alerts) = tokio::join!(join_all(asked), self.alert_list(now, DAY));
        let alerts = alerts.unwrap_or_else(|error| {
            warn!("the alerts stay as they were: {error:?}");
            self.feed.snapshot().alerts.clone()
        });

        let mut known = self.known.lock().unwrap();
        for (series, samples) in answers.into_iter().flatten() {
            known.answers.insert(series, now, samples);
        }
        known.answers.expire(now);
        self.feed
            .publish(known.snapshot(&self.registry, now, alerts));
        debug!("the tick took {:?}", started.elapsed());
    }

    /// asks [Named::HISTORY], one series at a time so that the ticks never
    /// wait for it: at the start, and whenever a tick meets a
    /// state it cannot tell the start of
    async fn look_back(self: Arc<Self>) {
        loop {
            let mut answered = true;
            for series in Named::HISTORY {
                let promql = series.promql(&self.registry, "", Named::EVER);
                let asked = now();
                match self.patient.query(&promql).await {
                    Ok(samples) => {
                        let mut known = self.known.lock().unwrap();
                        known.history.insert(series, asked, samples);
                    }
                    Err(error) => {
                        warn!("{} did not answer: {error:#}", series.name());
                        answered = false;
                    }
                }
            }
            // the next tick takes what was answered; what it is still unsure
            // of is not worth asking again soon
            tokio::time::sleep(2 * TICK).await;
            if answered && self.unsure() {
                tokio::time::sleep(HISTORY).await;
            }
            while !self.unsure() {
                tokio::time::sleep(TICK).await;
            }
        }
    }

    fn unsure(&self) -> bool {
        self.known.lock().unwrap().memory.unsure()
    }

    async fn follow_trends(self: Arc<Self>) {
        loop {
            match self.build_trends().await {
                Ok(trends) => {
                    self.trends.send_replace(Some(Arc::new(trends)));
                }
                Err(error) => warn!("the trends stay as they were: {error:#}"),
            }
            tokio::time::sleep(TRENDS).await;
        }
    }

    async fn build_trends(&self) -> eyre::Result<Trends> {
        let now = now();
        let grid = trends::over(now);
        let mut answers = trends::Answers::default();
        for series in trends::SERIES {
            let over = series.promql(&self.registry, "", (grid.step / 1_000) as u64);
            let going_on = series.promql(&self.registry, "", trends::going_on(now));
            let answer = tokio::try_join!(
                self.patient
                    .range(&over, grid.from, grid.to(), grid.step / 1_000),
                self.patient.query(&going_on),
            )?;
            answers.0.insert(series, answer);
        }
        Ok(trends::build(&self.registry, &answers, now))
    }

    pub async fn trends(&self) -> Result<Arc<Trends>, Refusal> {
        let mut trends = self.trends.subscribe();
        let first = trends.wait_for(Option::is_some);
        match tokio::time::timeout(FIRST_TRENDS, first).await {
            Ok(Ok(trends)) => Ok(trends.clone().expect("waited for")),
            _ => Err(Refusal::Unavailable("the trends are not built yet".into())),
        }
    }

    pub fn feed(&self) -> &Arc<Feed> {
        &self.feed
    }

    /// what every node that answers in time says of the alerts that fire,
    /// and of those that fired within `range` ms
    async fn seen(&self, range: i64) -> BTreeMap<Hostname, Seen> {
        let fired = Named::FiredWithin.promql(&self.registry, "", (range / 1_000) as u64);
        let asked = self.peers.iter().map(|(node, prometheus)| {
            let fired = fired.clone();
            async move {
                let (alerts, fired) = tokio::join!(prometheus.alerts(), prometheus.query(&fired));
                match (alerts, fired) {
                    (Ok(alerts), Ok(fired)) => Some((node, Seen::new(&alerts, &fired))),
                    (Err(error), _) | (_, Err(error)) => {
                        debug!("{node} did not say what it sees: {error:#}");
                        None
                    }
                }
            }
        });
        let answers = join_all(asked).await;
        let now = now();
        let mut said = self.said.lock().unwrap();
        for (node, seen) in answers.into_iter().flatten() {
            said.seen.insert((node.clone(), range), (now, seen));
        }
        said.seen.retain(|_, (at, _)| now - *at <= KEEP);
        said.seen
            .iter()
            .filter(|((_, asked), _)| *asked == range)
            .map(|((node, _), (_, seen))| (node.clone(), seen.clone()))
            .collect()
    }

    /// the alerts firing now, then those resolved within `range` ms
    async fn alert_list(&self, now: i64, range: i64) -> Result<Vec<Alert>, Refusal> {
        // the history reaches a day further back, for when what resolved
        // within the range began
        let span = range + DAY;
        let step = alerts::step_within(span);
        let history = Named::Firing.promql(&self.registry, "", 60);
        let (firing, history, seen) = tokio::join!(
            self.alertmanager.firing(now),
            self.prometheus
                .range(&history, now - span, now, step / 1_000),
            self.seen(range),
        );
        let history = history.map_err(unavailable)?;
        let firing: Option<Vec<ClusterAlert>> = {
            let mut said = self.said.lock().unwrap();
            match firing {
                Ok(firing) => said.firing = Some((now, firing)),
                Err(error) => warn!("the alertmanager did not answer: {error:#}"),
            }
            said.firing
                .as_ref()
                .filter(|(at, _)| now - at <= KEEP)
                .map(|(_, firing)| firing.clone())
        };
        let episodes = alerts::episodes(&history, step);

        {
            let mut summaries = self.summaries.lock().unwrap();
            for alert in firing.iter().flatten() {
                if let Some(summary) = alert.annotations.get("summary") {
                    summaries.insert(alert.fingerprint.clone(), summary.clone());
                }
            }
        }
        let missing = {
            let summaries = self.summaries.lock().unwrap();
            let mut recalled = self.recalled.lock().unwrap();
            let missing: Vec<AlertId> = episodes
                .keys()
                .filter(|id| !summaries.contains_key(id) && !recalled.contains(id))
                .cloned()
                .collect();
            recalled.extend(missing.iter().cloned());
            !missing.is_empty()
        };
        if missing {
            self.recall_summaries(now - span, now).await;
        }

        let summaries = self.summaries.lock().unwrap().clone();
        Ok(alerts::list(&Sources {
            now,
            range,
            firing: firing.as_deref(),
            episodes: &episodes,
            step,
            seen: &seen,
            summaries: &summaries,
        }))
    }

    /// every notice line logged over `[from, to]`, epoch ms, for one alert or all
    async fn notices(
        &self,
        alert: Option<&AlertId>,
        from: i64,
        to: i64,
    ) -> Vec<(Hostname, i64, NoticeLine)> {
        let asked = logs::notices(&self.registry, alert)
            .into_iter()
            .map(|logql| async move {
                self.loki
                    .range(
                        &logql,
                        from * 1_000_000,
                        to * 1_000_000,
                        5_000,
                        Direction::Forward,
                    )
                    .await
            });
        let mut notices = Vec::new();
        for answer in join_all(asked).await {
            match answer {
                Ok(entries) => notices.extend(entries.into_iter().filter_map(|entry| {
                    let notice = NoticeLine::find(&entry.line)?;
                    let by = Hostname::from(entry.labels.get("machine")?.as_str());
                    Some((by, entry.ns / 1_000_000, notice))
                })),
                Err(error) => warn!("no notices from loki: {error:#}"),
            }
        }
        notices.sort_by_key(|(_, at, _)| *at);
        notices
    }

    /// summaries of alerts that resolved before this phoebe saw them fire,
    /// from the notices any node logged of them
    async fn recall_summaries(&self, from: i64, to: i64) {
        let notices = self.notices(None, from, to).await;
        let mut summaries = self.summaries.lock().unwrap();
        for (_, _, notice) in notices {
            summaries.entry(notice.alert).or_insert(notice.summary);
        }
    }

    pub async fn alerts(&self, range: i64) -> Result<Vec<Alert>, Refusal> {
        self.alert_list(now(), range).await
    }

    pub async fn alert(&self, id: &AlertId) -> Result<AlertDetail, Refusal> {
        let now = now();
        let alert = self
            .alert_list(now, 7 * DAY)
            .await?
            .into_iter()
            .find(|alert| alert.id == *id)
            .ok_or_else(|| Refusal::Missing(format!("no alert {id}")))?;
        let to = match alert.state {
            AlertState::Firing => now,
            AlertState::Resolved { at } => (at.0 + 10 * 60_000).min(now),
        };
        // the longest a rule waits before it fires
        let from = alert.starts_at.0 - 70 * 60_000;
        let step = alerts::step_within(to - from);
        let on: Vec<String> = alert
            .labels
            .iter()
            .map(|(name, value)| promql::matcher(name, value))
            .collect();
        let history = Named::Alerts.promql(&self.registry, &on.join(", "), 60);

        let nodes = self.peers.iter().map(|(node, prometheus)| {
            let history = history.clone();
            let since = alert.starts_at.0;
            async move {
                match prometheus.range(&history, from, to, step / 1_000).await {
                    Ok(ranges) => alerts::timeline(node, &ranges, since, to, step),
                    Err(error) => {
                        debug!("{node} is left out of the timeline: {error:#}");
                        Vec::new()
                    }
                }
            }
        });
        let (timelines, notices, chart) = tokio::join!(
            join_all(nodes),
            self.notices(Some(id), from, to),
            self.alert_chart(&alert, to),
        );
        let mut timeline: Vec<TimelineEntry> = timelines.into_iter().flatten().collect();
        timeline.extend(
            notices
                .into_iter()
                .filter(|(_, _, notice)| notice.delivered > 0)
                .map(|(by, at, notice)| TimelineEntry::Notified {
                    at: Ms(at),
                    by,
                    resolved: notice.resolved,
                }),
        );
        timeline.sort_by_key(entry_at);
        Ok(AlertDetail {
            alert,
            timeline,
            chart,
        })
    }

    /// the chart of what fired the alert, from an hour before it did
    async fn alert_chart(&self, alert: &Alert, to: i64) -> Option<Charts> {
        let metric = charts::chart_of_rule(&alert.rule)?;
        let of = match metric {
            Metric::Latency => Subject::Service(alert.service.clone()?),
            _ => Subject::Machine(alert.machine.clone()?),
        };
        let from = (alert.starts_at.0 - 3_600_000).max(to - 7 * DAY);
        let charts = self.draw(&of, Some(metric), Grid::between(from, to)).await;
        charts
            .inspect_err(|refusal| warn!("no chart for alert {}: {refusal:?}", alert.id))
            .ok()
            .filter(|charts| !charts.charts.is_empty())
    }

    pub async fn charts(&self, query: &ChartsQuery) -> Result<Arc<Charts>, Refusal> {
        // the last point waits for the scrape that ends it. a range the
        // browser named is checked against the clock it can see
        let settled = now() - SCRAPE;
        let grid = match query.window {
            Window::Last(_) => query.window.grid(settled)?,
            Window::Between(from, to) => {
                query.window.grid(now())?;
                Grid::between(from.0, to.0.min(settled))
            }
        };
        {
            let kept = self.charts.lock().unwrap();
            let found = kept
                .iter()
                .find(|(on, charts)| *on == grid && charts.of == query.of);
            if let Some((_, charts)) = found {
                return Ok(charts.clone());
            }
        }
        let charts = Arc::new(self.draw(&query.of, None, grid).await?);
        let mut kept = self.charts.lock().unwrap();
        if kept.len() == CHARTS {
            kept.remove(0);
        }
        kept.push((grid, charts.clone()));
        Ok(charts)
    }

    /// every chart of `of` on `grid`, or the one of `metric`
    async fn draw(
        &self,
        of: &Subject,
        metric: Option<Metric>,
        grid: Grid,
    ) -> Result<Charts, Refusal> {
        let (mut plans, on) = charts::plans(&self.registry, of)?;
        plans.retain(|plan| metric.is_none_or(|metric| plan.metric == metric));
        let step = grid.step / 1_000;
        let ask = |series: &Named| {
            let promql = series.promql(&self.registry, &on, step as u64);
            async move {
                self.prometheus
                    .range(&promql, grid.from, grid.to(), step)
                    .await
            }
        };
        let answers = try_join_all(
            plans
                .iter()
                .map(|plan| try_join_all(plan.series.iter().map(ask))),
        )
        .await
        .map_err(unavailable)?;
        Ok(Charts {
            of: of.clone(),
            from: Ms(grid.from),
            step_ms: grid.step,
            points: grid.points as u32,
            charts: plans
                .iter()
                .zip(&answers)
                .filter_map(|(plan, answers)| plan.chart(&self.registry, answers, &grid))
                .collect(),
        })
    }

    pub async fn logs(&self, query: &LogPageQuery) -> Result<LogPage, Refusal> {
        let logql = logs::logql(&self.registry, &query.lines)?;
        let limit = query.limit.clamp(1, LogPageQuery::MAX_LIMIT);
        let cursor = query
            .before
            .as_deref()
            .map(logs::Cursor::parse)
            .transpose()?;
        let end = cursor.map_or(now() * 1_000_000 + 1, |cursor| cursor.ns + 1);
        let shown = cursor.map_or(0, |cursor| cursor.shown);
        let entries = self
            .loki
            .range(
                &logql,
                end - LOG_HISTORY * 1_000_000,
                end,
                limit + shown + 1,
                Direction::Backward,
            )
            .await
            .map_err(unavailable)?;
        Ok(logs::page(entries, cursor, limit))
    }

    pub async fn tail(
        &self,
        query: &LogQuery,
    ) -> Result<impl Stream<Item = LogEvent> + Send + use<>, Refusal> {
        let logql = logs::logql(&self.registry, query)?;
        let lines = self
            .loki
            .tail(&logql, now() * 1_000_000)
            .await
            .map_err(unavailable)?;
        Ok(lines.map(|entries| LogEvent::Lines {
            lines: logs::batch(entries, TAIL_BATCH),
        }))
    }
}

fn entry_at(entry: &TimelineEntry) -> Ms {
    match entry {
        TimelineEntry::Pending { at, .. }
        | TimelineEntry::Firing { at, .. }
        | TimelineEntry::Resolved { at, .. }
        | TimelineEntry::Notified { at, .. } => *at,
    }
}
