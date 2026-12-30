//! the real fleet, as one node's Prometheus, Loki and Alertmanager hold
//! it. a task asks for what moves at every scrape and publishes it to every
//! open stream ([snapshot], [since]); two more ask in the background for
//! since when each state holds and for the last day of everything
//! ([trends]). every other route asks the stores when a browser does. each
//! answer is parsed where it arrives ([prometheus], [loki],
//! [alertmanager]), and every PromQL is in [promql]

pub mod alertmanager;
pub mod alerts;
pub mod feed;
pub mod hook;
pub mod latency;
pub mod logs;
pub mod loki;
pub mod prometheus;
pub mod promql;
pub mod read;
pub mod registry;
pub mod since;
pub mod snapshot;
pub mod tape;
pub mod trends;
pub mod volume;

#[cfg(test)]
mod test;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use futures_util::future::{join_all, try_join_all};
use log::{debug, warn};

use self::{
    alertmanager::Alertmanager,
    alerts::NoticeLine,
    loki::{Direction, Loki},
    prometheus::Prometheus,
    promql::Named,
    registry::Registry,
    snapshot::{Answers, Memory, Tick},
    tape::Tapes,
};
use super::{
    feed::Feed,
    grid::{Grid, SCRAPE},
    query::{LatencyQuery, LogQuery, Range, Refusal, Window},
    wire::*,
};

const TICK: Duration = Duration::from_secs(15);
/// how long a tick waits for an answer, before the last one stands in
const QUICK: Duration = Duration::from_secs(5);
/// how long the background's walks over everything kept may take
const PATIENT: Duration = Duration::from_secs(90);
/// how often the background asks since when a state holds, if a tick could
/// not tell and asking again just now did not either
const HISTORY: Duration = Duration::from_secs(600);
/// how often the trends and volumes are brought up to date before a browser
/// asks
const TRENDS: Duration = Duration::from_secs(60);
/// how long the node's stores may take to answer
const LOCAL: Duration = Duration::from_secs(10);
/// how long another node's Prometheus may take to tell of its alerts
const PEER: Duration = Duration::from_secs(2);
const DAY: i64 = 24 * 3_600_000;

pub struct Live {
    registry: Registry,
    /// the node whose stores it reads
    node: Hostname,
    prometheus: Prometheus,
    /// the same Prometheus, for what takes long
    patient: Prometheus,
    alertmanager: Alertmanager,
    loki: Loki,
    /// every node's Prometheus, that one's included, in registry order
    peers: Vec<(Hostname, Prometheus)>,
    feed: Arc<Feed>,
    known: Mutex<Known>,
    /// the trends known, by whether the window moves on and by step: reading
    /// another time neither holds up the windows that do nor takes the place
    /// of what is known of them
    trends: Tapes<(bool, i64), Trends>,
    /// the lines counted, by which they are and then as the trends are
    volumes: Tapes<(LogQuery, bool, i64), LogVolume>,
    alerts: Mutex<alerts::Memory>,
    sources: feed::Kept,
}

#[derive(Default)]
struct Known {
    answers: Answers,
    history: Answers,
    memory: Memory,
}

impl Known {
    fn snapshot(
        &mut self,
        registry: &Registry,
        node: &Hostname,
        now: i64,
        alerts: Vec<Alert>,
    ) -> Snapshot {
        let tick = Tick {
            registry,
            node,
            now,
            answers: &self.answers,
            history: &self.history,
        };
        snapshot::build(&tick, &mut self.memory, alerts)
    }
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
    /// the fleet as the stores of `node` hold it, one of the registry's nodes
    pub fn new(registry: Registry, node: Hostname) -> Arc<Self> {
        let ports = registry.ports;
        let prometheus = Prometheus::new(registry.url(&node, ports.prometheus), LOCAL);
        let patient = Prometheus::new(registry.url(&node, ports.prometheus), PATIENT);
        let alertmanager = Alertmanager::new(registry.url(&node, ports.alertmanager), LOCAL);
        let loki = Loki::new(
            format!("{}:{}", registry.machines[&node].address, ports.loki),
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
        let empty = known.snapshot(&registry, &node, now(), Vec::new());
        Arc::new(Self {
            prometheus,
            patient,
            alertmanager,
            loki,
            peers,
            feed: Feed::new(empty),
            known: Mutex::new(known),
            trends: Tapes::default(),
            volumes: Tapes::default(),
            alerts: Mutex::new(alerts::Memory::default()),
            sources: feed::Kept::default(),
            node,
            registry,
        })
    }

    /// publishes the fleet as it is now, before anyone can read it, then at
    /// every tick after
    pub async fn run(self: &Arc<Self>) {
        self.tick().await;
        tokio::spawn(self.clone().keep_sources());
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
        tokio::spawn(self.clone().keep_summaries());
        tokio::spawn(self.clone().look_back());
        tokio::spawn(self.clone().follow_trends());
    }

    /// the fleet as it is now, asked once, with the alerts that resolved within
    /// `range` ms. refused when this node's stores leave out any of it, as what
    /// is missing would read as gone
    pub async fn look(&self, range: i64) -> Result<Snapshot, Refusal> {
        let silent = self.tick().await;
        if let Some((node, store)) = silent.iter().find(|(node, _)| *node == self.node) {
            let reason = format!("{node}'s {store} did not answer all it was asked");
            return Err(Refusal::Unavailable(reason));
        }
        let recalled = tokio::time::timeout(QUICK, self.recall_summaries(range)).await;
        if recalled.is_err() {
            warn!("loki did not say in {QUICK:?} what every past alert was about");
        }
        let mut snapshot = Snapshot::clone(&self.feed.snapshot());
        snapshot.alerts = self.alerts(range);
        for node in &mut snapshot.nodes {
            node.prometheus &= !silent.iter().any(|(silent, _)| *silent == node.name);
        }
        Ok(snapshot)
    }

    /// publishes the fleet as it is now, and tells which stores, of which
    /// nodes, did not answer all they were asked
    async fn tick(&self) -> Vec<(Hostname, &'static str)> {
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
        let (answers, mut silent) = tokio::join!(join_all(asked), self.learn_alerts(now));
        if answers.iter().any(Option::is_none) {
            silent.push((self.node.clone(), "prometheus"));
        }
        let alerts = self.alerts.lock().unwrap().list(now, DAY);

        let mut known = self.known.lock().unwrap();
        for (series, samples) in answers.into_iter().flatten() {
            known.answers.insert(series, now, samples);
        }
        known.answers.expire(now);
        self.feed
            .publish(known.snapshot(&self.registry, &self.node, now, alerts));
        debug!("the tick took {:?}", started.elapsed());
        silent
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
        let trends = async || {
            for range in Range::ALL {
                if let Err(refusal) = self.trends(Window::Last(range)).await {
                    warn!("the trends stay as they were: {refusal:?}");
                }
            }
        };
        loop {
            tokio::join!(trends(), self.count_all());
            tokio::time::sleep(TRENDS).await;
        }
    }

    /// the points of `window` that are measured: the last waits for the
    /// scrape that ends it. one the browser named is checked against the
    /// clock it can see
    fn grid(window: Window) -> Result<Grid, Refusal> {
        let settled = now() - SCRAPE;
        match window {
            Window::Last(_) => window.grid(settled),
            Window::Between(from, to) => {
                window.grid(now())?;
                Ok(Grid::between(from.0, to.0.min(settled)))
            }
        }
    }

    pub async fn trends(&self, window: Window) -> Result<Trends, Refusal> {
        let grid = Self::grid(window)?;
        let tape = self.trends.of((window.moves_on(), grid.step));
        let mut tape = tape.lock().await;
        for part in tape.missing(&grid, usize::MAX) {
            let asked = trends::SERIES.map(|series| async move {
                let answer = self.ranges(series, "", &part).await?;
                eyre::Ok((series, answer))
            });
            let answers = try_join_all(asked).await.map_err(unavailable)?;
            let answers = answers.into_iter().collect();
            tape.learn(trends::build(&self.registry, &answers, &part));
        }
        Ok(tape.on(&grid))
    }

    async fn ranges(
        &self,
        series: Named,
        on: &str,
        grid: &Grid,
    ) -> eyre::Result<Vec<prometheus::Range>> {
        let step = grid.step / 1_000;
        let promql = series.promql(&self.registry, on, step as u64);
        self.patient
            .range(&promql, grid.from, grid.to(), step)
            .await
    }

    pub async fn latency(&self, query: &LatencyQuery) -> Result<Latency, Refusal> {
        let id = &query.service;
        let service = self
            .registry
            .service(id)
            .ok_or_else(|| Refusal::Missing(format!("no service {id}")))?;
        let grid = Self::grid(query.window)?;
        let on = latency::matchers(id);
        let [took, failing] = latency::SERIES.map(|series| self.ranges(series, &on, &grid));
        let answers = tokio::try_join!(took, failing).map_err(unavailable)?;
        Ok(latency::build(
            &self.registry,
            service,
            answers.into(),
            &grid,
        ))
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn node(&self) -> &Hostname {
        &self.node
    }

    pub fn feed(&self) -> &Arc<Feed> {
        &self.feed
    }

    /// asks the cluster what fires, and each node what it fired since it was
    /// last asked. one that does not answer is asked for all of it next time,
    /// and told of here
    async fn learn_alerts(&self, now: i64) -> Vec<(Hostname, &'static str)> {
        let nodes = self.peers.iter().map(|(node, prometheus)| async move {
            let window = self.alerts.lock().unwrap().missing(node, now);
            let fired = Named::Fired.promql(&self.registry, "", window);
            match prometheus.samples(&fired).await {
                Ok(history) => {
                    self.alerts.lock().unwrap().learn(node, now, &history);
                    None
                }
                Err(error) => {
                    debug!("{node} did not say what it fired: {error:#}");
                    Some((node.clone(), "prometheus"))
                }
            }
        });
        let (cluster, silent) = tokio::join!(self.alertmanager.firing(now), join_all(nodes));
        let mut silent: Vec<_> = silent.into_iter().flatten().collect();
        let mut alerts = self.alerts.lock().unwrap();
        match cluster {
            Ok(firing) => alerts.learn_cluster(now, firing),
            Err(error) => {
                warn!("the alertmanager did not answer: {error:#}");
                silent.push((self.node.clone(), "alertmanager"));
            }
        }
        silent
    }

    async fn keep_summaries(self: Arc<Self>) {
        loop {
            self.recall_summaries(alerts::REMEMBERED).await;
            tokio::time::sleep(2 * TICK).await;
        }
    }

    /// finds the summaries of alerts that were over before this phoebe saw
    /// them fire, over the last `range` ms: any node that told of one logged
    /// what it told
    async fn recall_summaries(&self, range: i64) {
        let mut to = now();
        let Some(since) = self.alerts.lock().unwrap().unexplained(to) else {
            return;
        };
        let since = since.max(to - range);
        // Loki answers for its retention at most, the latest week soonest
        while to > since {
            let from = since.max(to - 7 * DAY);
            let notices = self.notices(None, from, to).await;
            let mut alerts = self.alerts.lock().unwrap();
            for (_, at, notice) in notices {
                alerts.learn_summary(&notice.alert, at, notice.summary);
            }
            to = from;
        }
    }

    /// every notice line logged over `[from, to]`, epoch ms, for one alert or all
    async fn notices(
        &self,
        alert: Option<&Fingerprint>,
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

    /// the alerts firing now, then those that resolved within `range` ms
    pub fn alerts(&self, range: i64) -> Vec<Alert> {
        self.alerts.lock().unwrap().list(now(), range)
    }

    pub async fn alert(&self, id: &AlertId) -> Result<AlertDetail, Refusal> {
        let now = now();
        let find = || {
            id.find(self.alerts(alerts::REMEMBERED))
                .ok_or_else(|| Refusal::Missing(format!("no alert {id}")))
        };
        let alert = find()?;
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
        let told = id.alert();
        let (timelines, notices) =
            tokio::join!(join_all(nodes), self.notices(Some(&told), from, to));
        for (_, at, notice) in &notices {
            let summary = notice.summary.clone();
            self.alerts
                .lock()
                .unwrap()
                .learn_summary(&told, *at, summary);
        }
        let alert = find()?;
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
        Ok(AlertDetail { alert, timeline })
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
