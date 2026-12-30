//! `phoebe alerts`: what fires and what did, and how one alert went

use clap::Args;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::{
    Common, pair,
    suggest::Suggested,
    table,
    when::{Clock, Length, When},
};
use crate::web::{
    live::{alerts::REMEMBERED, logs::own_units, registry::Registry},
    query::Refusal,
    source::Source,
    wire::{
        Alert, AlertDetail, AlertId, AlertState, Hostname, Ms, Severity, Snapshot, TimelineEntry,
    },
};

#[derive(Args, Clone, Debug)]
pub struct Ask {
    /// The alert to tell all of, by the id the list gives it; the list unless
    /// given
    pub id: Option<String>,

    /// How far back to list the alerts that resolved: 3d, 14:30 or 2026-12-29
    #[arg(
        long,
        value_name = "TIME",
        default_value = "24h",
        conflicts_with = "id"
    )]
    pub since: When,

    #[command(flatten)]
    pub common: Common,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Answer {
    List(List),
    One(Box<One>),
}

#[derive(Clone, Debug, Serialize)]
pub struct List {
    pub at: Ms,
    /// the node it was read from
    pub node: Hostname,
    /// the alerts that resolved from here on are among these
    pub from: Ms,
    /// the firing ones first, then the latest to resolve
    pub alerts: Vec<Alert>,
    /// why `from` is later than was asked
    pub stopped: Option<String>,
    /// the nodes that did not say what they fired
    pub silent: Vec<Hostname>,
}

#[derive(Clone, Debug, Serialize)]
pub struct One {
    pub at: Ms,
    pub node: Hostname,
    #[serde(flatten)]
    pub detail: AlertDetail,
    /// the command for what was written around the time it began
    pub logs: String,
    pub silent: Vec<Hostname>,
}

pub async fn ask(source: &Source, ask: &Ask, zone: &TimeZone) -> Result<Answer, Refusal> {
    let at = source.now();
    let clock = Clock::new(zone, at);
    let node = source.node().clone();
    match &ask.id {
        None => {
            let since = clock.window(Some(&ask.since), None)?.0.unwrap_or(at);
            let from = since.max(Ms(at.0 - REMEMBERED));
            let fleet = source.look(at.0 - from.0).await?;
            Ok(Answer::List(List {
                at,
                node,
                from,
                stopped: (from > since).then(|| "no older alerts are kept".to_owned()),
                silent: silent(&fleet),
                alerts: fleet.alerts,
            }))
        }
        Some(id) => {
            let fleet = source.look(0).await?;
            let detail = source.alert(&AlertId::from(id.as_str())).await;
            let detail = detail.map_err(|refusal| match refusal {
                Refusal::Missing(reason) => {
                    Refusal::Missing(format!("{reason}; `phoebe alerts --since 31d` lists them"))
                }
                refusal => refusal,
            })?;
            Ok(Answer::One(Box::new(One {
                at,
                node,
                logs: logs(&detail, source.registry(), &clock, &ask.common),
                detail,
                silent: silent(&fleet),
            })))
        }
    }
}

/// the nodes whose Prometheus did not say what it fired
pub fn silent(fleet: &Snapshot) -> Vec<Hostname> {
    let silent = fleet.nodes.iter().filter(|node| !node.prometheus);
    silent.map(|node| node.name.clone()).collect()
}

/// what an alert is about as `phoebe logs` takes it: its unit, or its machine
/// where the unit is not known. none for the whole fleet
pub fn about(alert: &Alert, registry: &Registry) -> Option<String> {
    let machine = alert.machine.as_ref()?;
    let unit = alert.labels.get("name").cloned().or_else(|| {
        let id = alert.service.as_ref()?;
        own_units(id, registry.service(id)?).map(|_| id.name.0.clone())
    });
    Some(match unit {
        Some(unit) => format!("{machine}/{unit}"),
        None => machine.to_string(),
    })
}

/// the command for what was written when it began: when its condition came to
/// hold on the first node that fired it, which is before it did
fn logs(detail: &AlertDetail, registry: &Registry, clock: &Clock, common: &Common) -> String {
    let fired = detail.timeline.iter().find_map(|entry| match entry {
        TimelineEntry::Firing { at, node } => Some((*at, node)),
        _ => None,
    });
    let held = detail.timeline.iter().rev().find_map(|entry| match entry {
        TimelineEntry::Pending { at, node }
            if fired.is_some_and(|by| *at < by.0 && node == by.1) =>
        {
            Some(*at)
        }
        _ => None,
    });
    let began = clock.exact(held.unwrap_or(detail.alert.starts_at));
    let command = Suggested::new("logs", common);
    let command = match about(&detail.alert, registry) {
        Some(what) => command.word(&what),
        None => command,
    };
    command.flag("--around", Some(&began)).to_string()
}

/// `firing` or when it resolved, and how long it fired
fn ended(alert: &Alert, clock: &Clock) -> (String, Length) {
    let (until, end) = match alert.state {
        AlertState::Firing => ("firing".to_owned(), clock.now),
        AlertState::Resolved { at } => (clock.near(at), at),
    };
    (until, Length(end.0 - alert.starts_at.0))
}

pub fn severity(alert: &Alert) -> &'static str {
    match alert.severity {
        Severity::Page => "page",
        Severity::Info => "info",
    }
}

/// `alerts` in rows
pub fn rows(alerts: &[Alert], clock: &Clock) -> String {
    let head = ["from", "until", "for", "severity", "rule", "id", "summary"];
    let mut rows = vec![head.map(str::to_owned).to_vec()];
    rows.extend(alerts.iter().map(|alert| {
        let (until, lasted) = ended(alert, clock);
        vec![
            clock.near(alert.starts_at),
            until,
            lasted.to_string(),
            severity(alert).to_owned(),
            alert.rule.clone(),
            alert.id.to_string(),
            alert.summary.clone(),
        ]
    }));
    table(&rows, &[2])
}

fn missing(silent: &[Hostname]) -> String {
    let line = |node| {
        format!("prometheus does not answer on {node}, so what it alone fired may be missing\n")
    };
    silent.iter().map(line).collect()
}

fn is_firing(alert: &Alert) -> bool {
    alert.state == AlertState::Firing
}

impl super::Answer for Answer {
    fn text(&self, zone: &TimeZone) -> String {
        match self {
            Self::List(list) => list.text(&Clock::new(zone, list.at)),
            Self::One(one) => one.text(&Clock::new(zone, one.at)),
        }
    }
}

impl List {
    fn text(&self, clock: &Clock) -> String {
        let firing = self.alerts.iter().filter(|alert| is_firing(alert)).count();
        let mut text = format!(
            "{firing} firing, {} resolved from {}, seen from {}\n",
            self.alerts.len() - firing,
            clock.stretch(self.from, self.at),
            self.node,
        );
        text.push_str(&missing(&self.silent));
        if let Some(reason) = &self.stopped {
            text.push_str(&format!("it looked no further: {reason}\n"));
        }
        if !self.alerts.is_empty() {
            text.push_str(&rows(&self.alerts, clock));
        }
        text
    }
}

impl One {
    fn text(&self, clock: &Clock) -> String {
        let AlertDetail { alert, timeline } = &self.detail;
        let (until, lasted) = ended(alert, clock);
        let labels = alert.labels.iter().map(|(name, value)| pair(name, value));
        let nodes: Vec<&str> = alert.seen_by.iter().map(|node| &*node.0).collect();
        let began = clock.near(alert.starts_at);
        let fired = match alert.state {
            AlertState::Firing => format!("firing since {began}"),
            AlertState::Resolved { .. } => format!("fired from {began} to {until}"),
        };
        let mut text = format!(
            "{} ({}): {}\n{fired}, for {lasted}; it is {}, seen from {}\n",
            alert.rule,
            severity(alert),
            alert.summary,
            clock.head(),
            self.node,
        );
        text.push_str(&missing(&self.silent));
        text.push_str(&format!("fired by {}\n", nodes.join(", ")));
        text.push_str(&format!(
            "labels {}\n",
            labels.collect::<Vec<_>>().join(" ")
        ));
        for entry in timeline {
            let (at, said) = match entry {
                TimelineEntry::Pending { at, node } => (at, format!("pending on {node}")),
                TimelineEntry::Firing { at, node } => (at, format!("firing on {node}")),
                TimelineEntry::Resolved { at, node } => (at, format!("resolved on {node}")),
                TimelineEntry::Notified { at, by, resolved } => {
                    let what = if *resolved { "its end" } else { "it" };
                    (at, format!("{by} pushed {what}"))
                }
            };
            text.push_str(&format!("{}  {said}\n", clock.near(*at)));
        }
        text.push_str(&format!("what was written then: {}\n", self.logs));
        text
    }
}
