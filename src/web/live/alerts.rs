//! alerts as the fleet fired them: what fires now from the Alertmanager
//! cluster, each time one fired from every node's `ALERTS` series, and each
//! firing's timeline

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::{
    alertmanager::ClusterAlert,
    prometheus::{Labels, Range},
    snapshot::KEEP,
};
use crate::web::wire::{
    Alert, AlertId, AlertState, Fingerprint, Hostname, Ms, ServiceId, Severity, TimelineEntry,
};

/// how often every node evaluates its rules
pub const EVALUATION: i64 = 15_000;

/// the finest step, in whole evaluations, that keeps a range of `span` ms
/// under the 11,000 points Prometheus answers per series
pub fn step_within(span: i64) -> i64 {
    let evaluations = (span.max(1) as u64).div_ceil(10_000 * EVALUATION as u64) as i64;
    evaluations * EVALUATION
}

/// the labels an `ALERTS` series carries for its alert: its own, without
/// the metric's name and the state
pub fn alert_labels(series: &Labels) -> Labels {
    series
        .iter()
        .filter(|(name, _)| *name != "__name__" && *name != "alertstate")
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// a rule that fires leaves a sample at every evaluation, so an alert with
/// none for this long has stopped
const STOPPED: i64 = 2 * EVALUATION;
/// an alert that fires again within this long never stopped for whoever was
/// told of it: a value that wavers at its threshold and a Prometheus that
/// restarts are one firing
const AGAIN: i64 = 5 * 60_000;
/// how far back firings are remembered, a day past the longest range asked
/// about
pub const REMEMBERED: i64 = 31 * 24 * 3_600_000;
/// how much of what a node already told it is asked again, for samples that
/// arrive late and clocks that differ
const OVERLAP: i64 = 60_000;

/// every time one alert fired: the first and last moment of each, epoch ms,
/// oldest first
#[derive(Clone, Debug, Default, PartialEq)]
struct Fired {
    labels: Labels,
    spans: Vec<(i64, i64)>,
}

impl Fired {
    /// adds a stretch it fired over, as one with those it goes on from
    fn hold(&mut self, (mut first, mut last): (i64, i64)) {
        let from = self.spans.partition_point(|span| span.1 + AGAIN < first);
        let to = self.spans.partition_point(|span| span.0 <= last + AGAIN);
        if from < to {
            first = first.min(self.spans[from].0);
            last = last.max(self.spans[to - 1].1);
        }
        self.spans.splice(from..to, [(first, last)]);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Past {
    alerts: BTreeMap<Fingerprint, Fired>,
    /// when it was last asked; nothing it fired before is missing
    upto: i64,
}

impl Past {
    fn learn(&mut self, now: i64, history: &[Range]) {
        for series in history {
            let labels = alert_labels(&series.labels);
            let fired = self
                .alerts
                .entry(Fingerprint::of(&labels))
                .or_insert_with(|| Fired {
                    labels,
                    spans: Vec::new(),
                });
            for (at, value) in &series.points {
                if value.is_some() {
                    fired.hold((*at, *at));
                }
            }
        }
        self.alerts.retain(|_, fired| {
            fired.spans.retain(|(_, last)| *last >= now - REMEMBERED);
            !fired.spans.is_empty()
        });
        self.upto = self.upto.max(now);
    }

    fn firing(&self, alert: &Fingerprint) -> bool {
        let last = self.alerts.get(alert).and_then(|fired| fired.spans.last());
        last.is_some_and(|(_, last)| self.upto - last <= STOPPED)
    }
}

/// what the stores said of the fleet's alerts so far
#[derive(Clone, Debug, Default)]
pub struct Memory {
    /// what the cluster last said it fires, and when
    cluster: Option<(i64, Vec<ClusterAlert>)>,
    nodes: BTreeMap<Hostname, Past>,
    /// what each alert said when, epoch ms
    summaries: HashMap<Fingerprint, BTreeMap<i64, String>>,
    /// the firings that ended before had their summaries looked for
    looked: i64,
}

impl Memory {
    /// how far back `node` has to be asked at `now` for nothing to be
    /// missing, in seconds
    pub fn missing(&self, node: &Hostname, now: i64) -> u64 {
        let known = self.nodes.get(node).map_or(0, |past| past.upto);
        (((now - known).max(0) + OVERLAP).min(REMEMBERED) / 1_000) as u64
    }

    /// takes in what `node` fired since it was last asked: its
    /// `ALERTS{alertstate="firing"}` over [Memory::missing]
    pub fn learn(&mut self, node: &Hostname, now: i64, history: &[Range]) {
        self.nodes
            .entry(node.clone())
            .or_default()
            .learn(now, history);
    }

    pub fn learn_cluster(&mut self, now: i64, firing: Vec<ClusterAlert>) {
        for alert in &firing {
            if let Some(summary) = alert.annotations.get("summary") {
                let summary = summary.clone();
                self.learn_summary(&alert.fingerprint, alert.starts_at.0, summary);
            }
        }
        self.cluster = Some((now, firing));
    }

    pub fn learn_summary(&mut self, alert: &Fingerprint, at: i64, summary: String) {
        let said = self.summaries.entry(alert.clone()).or_default();
        said.insert(at, summary);
        said.retain(|then, _| at - then <= REMEMBERED);
    }

    /// since when there are firings that are over at `now` and lack their
    /// summary, each told of once
    pub fn unexplained(&mut self, now: i64) -> Option<i64> {
        let ended = std::mem::replace(&mut self.looked, now - AGAIN)..now - AGAIN;
        let alerts = self.nodes.values().flat_map(|past| &past.alerts);
        alerts
            .flat_map(|(alert, fired)| fired.spans.iter().map(move |span| (alert, *span)))
            .filter(|(alert, span)| ended.contains(&span.1) && self.said(alert, *span).is_none())
            .map(|(_, (first, _))| first)
            .min()
    }

    /// what `alert` last said of the firing over `span`, up to when its
    /// resolution was told
    fn said(&self, alert: &Fingerprint, (first, last): (i64, i64)) -> Option<&String> {
        let said = self
            .summaries
            .get(alert)?
            .range(first - AGAIN..=last + 2 * AGAIN);
        said.map(|(_, summary)| summary).next_back()
    }

    /// the alerts that fire at `now`, newest first, then each firing that
    /// ended within `range` ms, latest first
    pub fn list(&self, now: i64, range: i64) -> Vec<Alert> {
        let cluster: BTreeMap<&Fingerprint, &ClusterAlert> = self
            .cluster
            .iter()
            .filter(|(at, _)| now - at <= KEEP)
            .flat_map(|(_, firing)| firing)
            .map(|alert| (&alert.fingerprint, alert))
            .collect();
        let mut alerts: BTreeSet<&Fingerprint> = cluster.keys().copied().collect();
        alerts.extend(self.nodes.values().flat_map(|past| past.alerts.keys()));

        let mut firing = Vec::new();
        let mut resolved = Vec::new();
        for alert in alerts {
            let fired = self.fired(alert);
            let mut spans = fired.spans.as_slice();
            let on = self.firing_on(alert);
            let cluster = cluster.get(alert);
            let labels = cluster.map_or(&fired.labels, |alert| &alert.labels);
            let summary = |span| match self.said(alert, span) {
                Some(summary) => summary.clone(),
                None => fallback_summary(labels),
            };
            let last = spans.last().copied();
            let current = match (cluster, last) {
                // the firing the cluster tells of may have begun before it
                // was told
                (Some(cluster), Some((first, last))) if last + AGAIN >= cluster.starts_at.0 => {
                    Some((first.min(cluster.starts_at.0), true))
                }
                (Some(cluster), _) => Some((cluster.starts_at.0, false)),
                // the cluster has not heard of it yet, or did not answer
                (None, Some((first, _))) if !on.is_empty() => Some((first, true)),
                (None, _) => None,
            };
            if let Some((first, seen)) = current {
                spans = &spans[..spans.len() - usize::from(seen)];
                let state = AlertState::Firing;
                let summary = summary((first, now));
                firing.push(make(alert, labels, state, Ms(first), summary, on));
            }
            for (first, last) in spans {
                let at = last + EVALUATION;
                if at < now - range {
                    continue;
                }
                let state = AlertState::Resolved { at: Ms(at) };
                let by = self.fired_on(alert, (*first, *last));
                let summary = summary((*first, *last));
                resolved.push((at, make(alert, labels, state, Ms(*first), summary, by)));
            }
        }
        firing.sort_by_key(|alert| std::cmp::Reverse(alert.starts_at));
        resolved.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        firing.extend(resolved.into_iter().map(|(_, alert)| alert));
        firing
    }

    fn fired(&self, alert: &Fingerprint) -> Fired {
        let mut all = Fired::default();
        for fired in self
            .nodes
            .values()
            .filter_map(|past| past.alerts.get(alert))
        {
            all.labels.clone_from(&fired.labels);
            for span in &fired.spans {
                all.hold(*span);
            }
        }
        all
    }

    fn firing_on(&self, alert: &Fingerprint) -> Vec<Hostname> {
        let latest = self.nodes.values().map(|past| past.upto).max();
        self.nodes
            .iter()
            .filter(|(_, past)| latest.is_some_and(|latest| latest - past.upto <= KEEP))
            .filter(|(_, past)| past.firing(alert))
            .map(|(node, _)| node.clone())
            .collect()
    }

    fn fired_on(&self, alert: &Fingerprint, span: (i64, i64)) -> Vec<Hostname> {
        let within = |fired: &Fired| {
            let mut spans = fired.spans.iter();
            spans.any(|(first, last)| *first <= span.1 && *last >= span.0)
        };
        self.nodes
            .iter()
            .filter(|(_, past)| past.alerts.get(alert).is_some_and(within))
            .map(|(node, _)| node.clone())
            .collect()
    }
}

fn make(
    alert: &Fingerprint,
    labels: &Labels,
    state: AlertState,
    starts_at: Ms,
    summary: String,
    seen_by: Vec<Hostname>,
) -> Alert {
    let label = |name: &str| labels.get(name).map(String::as_str);
    Alert {
        id: AlertId::new(alert, starts_at),
        rule: label("alertname").unwrap_or("unknown").to_owned(),
        severity: match label("severity") {
            Some("page") => Severity::Page,
            _ => Severity::Info,
        },
        state,
        starts_at,
        machine: label("machine").map(Hostname::from),
        service: label("service")
            .zip(label("machine"))
            .map(|(name, machine)| ServiceId::new(machine, name)),
        summary,
        seen_by,
        labels: labels.clone(),
    }
}

/// what an alert is about when its own summary is lost: it resolved
/// before this phoebe started, and no notice of it was ever logged
fn fallback_summary(labels: &Labels) -> String {
    let rule = labels.get("alertname").map_or("an alert", String::as_str);
    let about = labels.get("service").or_else(|| labels.get("name"));
    match (about, labels.get("machine")) {
        (Some(service), Some(machine)) => format!("{rule} for {service} on {machine}"),
        (Some(service), None) => format!("{rule} for {service}"),
        (None, Some(machine)) => format!("{rule} on {machine}"),
        (None, None) => rule.to_owned(),
    }
}

/// one node's pending, firing and resolved for the episode of an alert
/// that fired at `since`, from its `ALERTS` of every state up to `to`,
/// sampled every `step` ms. an earlier episode the range reaches back to is
/// left out: the alert is the one firing since then
pub fn timeline(
    node: &Hostname,
    history: &[Range],
    since: i64,
    to: i64,
    step: i64,
) -> Vec<TimelineEntry> {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum State {
        Pending,
        Firing,
    }
    let mut states: BTreeMap<i64, State> = BTreeMap::new();
    for series in history {
        let state = match series.labels.get("alertstate").map(String::as_str) {
            Some("firing") => State::Firing,
            Some("pending") => State::Pending,
            _ => continue,
        };
        for (t, value) in &series.points {
            if value.is_some() {
                let held = states.entry(*t).or_insert(state);
                *held = (*held).max(state);
            }
        }
    }

    let gap = 2 * step.max(EVALUATION);
    let mut entries = Vec::new();
    let mut previous: Option<(i64, State)> = None;
    let close = |entries: &mut Vec<TimelineEntry>, (at, state): (i64, State)| {
        if state == State::Firing {
            entries.push(TimelineEntry::Resolved {
                at: Ms(at + EVALUATION),
                node: node.clone(),
            });
        }
    };
    for (&t, &state) in &states {
        let continues = previous.is_some_and(|(at, _)| t - at <= gap);
        if !continues && let Some(previous) = previous {
            close(&mut entries, previous);
        }
        let was = previous.filter(|_| continues).map(|(_, state)| state);
        if was != Some(state) {
            let at = Ms(t);
            entries.push(match state {
                State::Pending => TimelineEntry::Pending {
                    at,
                    node: node.clone(),
                },
                State::Firing => TimelineEntry::Firing {
                    at,
                    node: node.clone(),
                },
            });
        }
        previous = Some((t, state));
    }
    if let Some(previous) = previous
        && to - previous.0 > gap
    {
        close(&mut entries, previous);
    }
    let episode = entries
        .iter()
        .rposition(|entry| matches!(entry, TimelineEntry::Resolved { at, .. } if at.0 <= since))
        .map_or(0, |resolved| resolved + 1);
    entries.split_off(episode)
}

/// the pushes among an alert's `notices`, the oldest first, for the episode
/// that fired at `since`: those of an earlier one end with the push of its end
pub fn pushes(notices: Vec<(Hostname, i64, NoticeLine)>, since: i64) -> Vec<TimelineEntry> {
    let earlier = notices
        .iter()
        .rposition(|(_, at, notice)| notice.resolved && *at <= since)
        .map_or(0, |end| end + 1);
    notices
        .into_iter()
        .skip(earlier)
        .filter(|(_, _, notice)| notice.delivered > 0)
        .map(|(by, at, notice)| TimelineEntry::Notified {
            at: Ms(at),
            by,
            resolved: notice.resolved,
        })
        .collect()
}

/// the line phoebe logs for each alert of every notice the hook gets, which
/// every node's Loki ends up holding
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeLine {
    pub alert: Fingerprint,
    pub resolved: bool,
    pub rule: String,
    pub summary: String,
    /// the devices it was pushed to, none unless it pages
    pub devices: usize,
    /// those that took it
    pub delivered: usize,
}

impl NoticeLine {
    /// what precedes the line's JSON, for LogQL to find it by
    pub const MARK: &str = "notice ";

    pub fn text(&self) -> String {
        format!(
            "{}{}",
            Self::MARK,
            serde_json::to_string(self).expect("a notice line always serializes")
        )
    }

    /// the notice in a log line, wherever the logger put it
    pub fn find(line: &str) -> Option<Self> {
        let start = line.find(concat!("notice ", "{\"alert\":"))?;
        serde_json::Deserializer::from_str(&line[start + Self::MARK.len()..])
            .into_iter()
            .next()?
            .ok()
    }
}
