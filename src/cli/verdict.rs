//! what the state of each thing means: how a machine and a service are doing,
//! and what is wrong with the fleet. web/src/lib/derive/status.ts says the
//! same to who opens the web app, and contract/problems.json holds the two to
//! each other

use std::collections::BTreeSet;

use serde::Serialize;

use super::count;
use crate::web::wire::{
    Alert, AlertId, AlertState, HeartbeatState, Hostname, Machine, MachineState, Ms, Service,
    Severity, Snapshot, UnitState,
};

/// the worst first
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    /// not working
    Bad,
    /// worth a look, and working
    Warn,
    /// nothing is known: its machine does not answer
    Unknown,
    /// a machine that may be off, and is
    Rest,
    Ok,
}

/// how a thing does, and why in a few words
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Verdict {
    pub health: Health,
    /// said next to its name
    pub say: String,
    pub since: Option<Ms>,
}

/// one thing that is wrong, wherever it was noticed
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub health: Health,
    pub title: String,
    /// the machine it is on, unless the title says it
    #[serde(rename = "where")]
    pub place: Option<Hostname>,
    pub since: Option<Ms>,
    /// the alert that says it
    pub alert: Option<AlertId>,
}

/// a, b and c
fn and(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// the host part of a probe target, a URL or `host:port`
fn host_of(target: &str) -> &str {
    let after = match target.split_once("://") {
        Some((scheme, after)) if scheme.chars().all(|c| c.is_ascii_lowercase()) => after,
        _ => target,
    };
    after.split(['/', ':', '?']).next().unwrap_or(after)
}

/// what an alert says happened; a rule not known here shows its name
pub fn alert_title(alert: &Alert) -> String {
    let label = |name: &str| alert.labels.get(name).map(String::as_str);
    let machine = alert.machine.as_ref().map(|machine| machine.0.as_str());
    let service = alert
        .service
        .as_ref()
        .map(|service| service.name.0.as_str());
    let volume = match label("mountpoint") {
        Some(mount) => format!("The volume {mount}"),
        None => "The disk".to_owned(),
    };
    let said = match alert.rule.as_str() {
        "UnitFailed" => {
            let unit = label("name").or(service).unwrap_or("A unit");
            Some(format!("{unit} failed"))
        }
        "MachineDown" => machine.map(|machine| format!("{machine} is down")),
        "ServiceUnreachable" => service
            .or(label("service"))
            .map(|name| format!("{name} cannot be reached")),
        "CertExpiring" => label("target").map(|target| {
            let host = host_of(target);
            format!("The certificate of {host} is about to expire")
        }),
        "DiskAlmostFull" => Some(format!("{volume} is almost full")),
        "DiskFillingFast" => Some(format!("{volume} is filling up fast")),
        "NodeUnhealthy" => machine.map(|machine| {
            let store = label("job").unwrap_or("A store");
            format!("{store} does not answer on {machine}")
        }),
        "LogsBacklog" => machine.map(|machine| format!("Logs are piling up on {machine}")),
        "ServiceStale" => service
            .or(label("service"))
            .map(|name| format!("{name} has gone quiet")),
        _ => None,
    };
    said.unwrap_or_else(|| alert.rule.clone())
}

/// the nodes that reach a service and those that do not, of those that tried
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach<'a> {
    pub ok: Vec<&'a str>,
    pub failing: Vec<&'a str>,
    /// when the first of the failing started to
    pub since: Option<Ms>,
}

/// a node reaches a service when every one of its probes does. none for a
/// service that no node probes
pub fn reach(service: &Service) -> Option<Reach<'_>> {
    let mut nodes: Vec<(&str, bool, Option<Ms>)> = Vec::new();
    for view in service.probes.iter().flat_map(|probe| &probe.views) {
        let node = view.node.0.as_str();
        match nodes.iter_mut().find(|(known, ..)| *known == node) {
            None => nodes.push((node, view.ok, view.since)),
            Some(known) if known.1 && !view.ok => *known = (node, false, view.since),
            Some(_) => {}
        }
    }
    let of = |ok: bool| nodes.iter().filter(move |node| node.1 == ok);
    (!nodes.is_empty()).then(|| Reach {
        ok: of(true).map(|node| node.0).collect(),
        failing: of(false).map(|node| node.0).collect(),
        since: of(false).filter_map(|node| node.2).min(),
    })
}

/// how a service does, and the same said where nothing else names it
pub fn service(service: &Service) -> (Verdict, String) {
    let name = &service.name;
    let verdict = |health, since, say: &str, title: String| {
        let say = say.to_owned();
        (Verdict { health, say, since }, title)
    };
    let plain = |health, since, say: &str| verdict(health, since, say, format!("{name}: {say}"));
    let unit = service.unit.as_ref().map(|unit| unit.state);
    let timer = service.unit.as_ref().and_then(|unit| unit.timer.as_ref());
    let since = service.unit.as_ref().and_then(|unit| unit.since);

    if unit == Some(UnitState::Failed) {
        return verdict(
            Health::Bad,
            since,
            "Its unit failed",
            format!("{name} failed"),
        );
    }
    let reach = reach(service);
    if let Some(reach) = reach.as_ref().filter(|reach| !reach.failing.is_empty()) {
        if reach.ok.is_empty() {
            let title = format!("No node reaches {name}");
            return verdict(Health::Bad, reach.since, "No node reaches it", title);
        }
        let who = and(&reach.failing);
        let title = format!("{who} cannot reach {name}");
        return verdict(
            Health::Warn,
            reach.since,
            &format!("{who} cannot reach it"),
            title,
        );
    }
    let quiet = || format!("{name} has gone quiet");
    let beat = service.heartbeat.as_ref();
    match beat.map(|beat| (beat.state, beat.healthy_at)) {
        Some((HeartbeatState::Late, healthy)) => {
            return verdict(Health::Bad, healthy, "Its heartbeat is late", quiet());
        }
        Some((HeartbeatState::Missing, healthy)) => {
            return verdict(Health::Bad, healthy, "It sends no heartbeat", quiet());
        }
        _ => {}
    }
    match (unit, timer) {
        (Some(UnitState::Activating), None) => {
            let title = format!("{name} is starting");
            verdict(Health::Warn, since, "Its unit is starting", title)
        }
        // what every node reaches is up, whatever its unit says
        _ if reach.is_some() => {
            let since = since.filter(|_| unit == Some(UnitState::Active));
            plain(Health::Ok, since, "Up")
        }
        // a job is starting for as long as it runs, and inactive until its
        // timer starts it again
        (Some(UnitState::Activating), Some(_)) => plain(Health::Ok, since, "Running"),
        (Some(UnitState::Inactive), Some(timer)) if timer.active => {
            plain(Health::Ok, since, "Waiting for its next run")
        }
        (Some(UnitState::Inactive), Some(_)) => {
            let title = format!("The timer of {name} is stopped");
            verdict(Health::Warn, since, "Its timer is stopped", title)
        }
        (Some(UnitState::Inactive), None) => {
            let title = format!("{name} is stopped");
            verdict(Health::Warn, since, "Its unit is stopped", title)
        }
        (Some(UnitState::Unknown), _) => {
            plain(Health::Unknown, None, "Its machine does not answer")
        }
        (None, _) if beat.is_some_and(|beat| beat.state == HeartbeatState::Unknown) => {
            plain(Health::Unknown, None, "Its machine does not answer")
        }
        _ => plain(Health::Ok, since, "Up"),
    }
}

pub fn machine(machine: &Machine) -> Verdict {
    let verdict = |health, since, say: String| Verdict { health, say, since };
    match &machine.state {
        MachineState::Down { since } => verdict(Health::Bad, *since, "Down".into()),
        MachineState::Resting { since } => verdict(Health::Rest, *since, "Resting".into()),
        MachineState::Up {
            booted_at, units, ..
        } => match units.as_ref().map(|units| units.failed.as_slice()) {
            None | Some([]) => verdict(Health::Ok, *booted_at, "Up".into()),
            Some([only]) => verdict(Health::Warn, only.since, format!("{} failed", only.name)),
            Some(failed) => {
                let say = count(failed.len(), "failed unit");
                verdict(Health::Warn, failed[0].since, say)
            }
        },
    }
}

/// everything wrong with the fleet, the worst first, then the newest. alerts
/// lead, and what the state shows that no alert has said yet follows, so that
/// this does not wait for a rule to fire
pub fn problems(fleet: &Snapshot) -> Vec<Problem> {
    let mut problems = Vec::new();
    let firing: Vec<&Alert> = fleet
        .alerts
        .iter()
        .filter(|alert| alert.state == AlertState::Firing)
        .collect();
    let mut said = BTreeSet::new();
    for alert in &firing {
        let title = alert_title(alert);
        let place = alert.machine.clone();
        let place = place.filter(|machine| !title.contains(&machine.0));
        // a service checked in two places fires twice, and says the same both
        // times
        if !said.insert((title.clone(), place.clone())) {
            continue;
        }
        problems.push(Problem {
            health: match alert.severity {
                Severity::Page => Health::Bad,
                Severity::Info => Health::Warn,
            },
            title,
            place,
            since: Some(alert.starts_at),
            alert: Some(alert.id.clone()),
        });
    }
    let mut seen = |health, title, place, since| {
        problems.push(Problem {
            health,
            title,
            place,
            since,
            alert: None,
        });
    };

    let mut down = BTreeSet::new();
    let units = fleet.services.iter().filter_map(|service| {
        let unit = service.unit.as_ref()?;
        Some((&service.machine, unit.name.as_str()))
    });
    let declared: BTreeSet<(&Hostname, &str)> = units.collect();
    for machine in &fleet.machines {
        let name = &machine.name;
        let on = |alert: &&&Alert| alert.machine.as_ref() == Some(name);
        match &machine.state {
            MachineState::Down { since } => {
                down.insert(name);
                let mut told = firing.iter().filter(on);
                if !told.any(|alert| alert.rule == "MachineDown") {
                    seen(Health::Bad, format!("{name} is down"), None, *since);
                }
            }
            MachineState::Resting { .. } => {}
            MachineState::Up { units, .. } => {
                for unit in units.iter().flat_map(|units| &units.failed) {
                    let mut told = firing.iter().filter(on);
                    if declared.contains(&(name, unit.name.as_str()))
                        || told.any(|alert| alert.labels.get("name") == Some(&unit.name))
                    {
                        continue;
                    }
                    let title = format!("{} failed", unit.name);
                    seen(Health::Warn, title, Some(name.clone()), unit.since);
                }
            }
        }
    }
    for service in &fleet.services {
        let (verdict, title) = self::service(service);
        let told = firing.iter().any(|alert| {
            alert
                .service
                .as_ref()
                .is_some_and(|about| about.machine == service.machine && about.name == service.name)
        });
        match verdict.health {
            Health::Bad if down.contains(&service.machine) => continue,
            Health::Bad | Health::Warn if !told => {}
            _ => continue,
        }
        let place = Some(service.machine.clone());
        let place = place.filter(|machine| !title.contains(&machine.0));
        seen(verdict.health, title, place, verdict.since);
    }
    let newest = |problem: &Problem| std::cmp::Reverse(problem.since.unwrap_or(Ms(0)));
    problems.sort_by_key(|problem| (problem.health, newest(problem)));
    problems
}
