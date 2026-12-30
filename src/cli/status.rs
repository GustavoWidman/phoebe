//! `phoebe status`: what is wrong now, and how each machine and service does

use std::collections::BTreeMap;

use clap::Args;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::{
    Common, alerts, count,
    suggest::Suggested,
    table,
    verdict::{self, Health, Problem, Verdict},
    what::{Name, What, closest},
    when::{Clock, Length},
    word,
};
use crate::web::{
    live::logs::own_units,
    query::Refusal,
    source::Source,
    wire::{
        Alert, AlertState, Hostname, Machine, MachineState, Ms, Service, ServiceId, Snapshot,
        Vitals, Volume,
    },
};

const DAY: i64 = 24 * 3_600_000;

#[derive(Args, Clone, Debug)]
pub struct Ask {
    /// MACHINE, SERVICE or MACHINE/SERVICE; the whole fleet unless given
    pub what: Option<String>,

    #[command(flatten)]
    pub common: Common,
}

#[derive(Clone, Debug, Serialize)]
pub struct Answer {
    pub at: Ms,
    /// the node it was read from
    pub node: Hostname,
    #[serde(flatten)]
    pub told: Told,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Told {
    Fleet(Fleet),
    Machine(Box<OneMachine>),
    /// on each machine that runs it
    Service {
        services: Vec<OneService>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Fleet {
    /// the worst first, then the newest
    pub problems: Vec<Problem>,
    /// the stores that do not answer, each where it is, unless a problem says
    /// so already
    pub silent: Vec<String>,
    /// in registry order
    pub machines: Vec<MachineRow>,
    pub services: Services,
    /// how many alerts resolved in the last 24 hours
    pub resolved: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct MachineRow {
    pub name: Hostname,
    pub health: Health,
    /// `up`, `down` or `resting`
    pub state: &'static str,
    /// since when; for one that is up, when it booted
    pub since: Option<Ms>,
    pub vitals: Option<Vitals>,
    /// the one with the least room left
    pub fullest: Option<Volume>,
    /// absent while it is not known
    pub failed_units: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Services {
    pub total: usize,
    pub ok: usize,
    /// those whose machine does not answer
    pub unknown: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct OneMachine {
    pub machine: Machine,
    pub verdict: Verdict,
    pub vitals: Option<Vitals>,
    pub services: BTreeMap<String, Verdict>,
    /// those that fire and those that resolved in the last 24 hours
    pub alerts: Vec<Alert>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OneService {
    pub service: Service,
    pub verdict: Verdict,
    /// milliseconds, the median of the nodes that reach it
    pub latency: Option<f64>,
    /// those that fire and those that resolved in the last 24 hours
    pub alerts: Vec<Alert>,
    /// the command for what its unit writes, when that is known
    pub logs: Option<String>,
}

pub async fn ask(source: &Source, ask: &Ask) -> Result<Answer, Refusal> {
    let registry = source.registry();
    let what = What::read(ask.what.as_deref(), registry)?;
    if let Some(Name::Unit(name)) = &what.name {
        return Err(no_service(source, ask, &what, name));
    }
    let at = source.now();
    let fleet = source.look(DAY).await?;
    let told = match (&what.name, &what.machine) {
        (Some(Name::Service(ids)), _) => {
            let of_it = |service: &&Service| {
                let id = ServiceId::new(&service.machine.0, &service.name.0);
                ids.contains(&id)
            };
            let services = fleet.services.iter().filter(of_it);
            Told::Service {
                services: services
                    .map(|service| one_service(source, ask, &fleet, service))
                    .collect(),
            }
        }
        (_, Some(name)) => {
            let machine = fleet.machines.iter().find(|machine| machine.name == *name);
            let machine =
                machine.ok_or_else(|| Refusal::Missing(format!("nothing is known of {name}")))?;
            Told::Machine(Box::new(one_machine(&fleet, machine)))
        }
        (_, None) => Told::Fleet(whole(&fleet)),
    };
    Ok(Answer {
        at,
        node: source.node().clone(),
        told,
    })
}

/// why there is no telling how `name` does, and what there is to read of it
fn no_service(source: &Source, ask: &Ask, what: &What, name: &str) -> Refusal {
    let registry = source.registry();
    let services = registry.services.keys();
    let running: Vec<&str> = services
        .clone()
        .filter(|id| id.name.0 == name)
        .map(|id| id.machine.0.as_str())
        .collect();
    if let (false, Some(machine)) = (running.is_empty(), &what.machine) {
        let running = running.join(", ");
        return Refusal::Missing(format!(
            "{name} is not a service of {machine}; it is on {running}"
        ));
    }
    let machines = registry.machines.keys().map(|name| name.0.as_str());
    let close = closest(name, services.map(|id| id.name.0.as_str()).chain(machines));
    let close = match close.is_empty() {
        true => String::new(),
        false => format!("; close to it: {}", close.join(", ")),
    };
    let logs = Suggested::new("logs", &ask.common).word(ask.what.as_deref().unwrap_or(name));
    Refusal::Missing(format!(
        "no machine or service {name:?}{close}; if it is a unit, `{logs}` reads what it writes"
    ))
}

pub fn whole(fleet: &Snapshot) -> Fleet {
    let problems = verdict::problems(fleet);
    let down = |name: &Hostname| {
        fleet.machines.iter().any(|machine| {
            machine.name == *name && matches!(machine.state, MachineState::Down { .. })
        })
    };
    let silent = fleet
        .nodes
        .iter()
        .filter(|node| !down(&node.name))
        .flat_map(|node| {
            let stores = [
                ("prometheus", node.prometheus),
                ("alertmanager", node.alertmanager),
                ("loki", node.loki),
                ("blackbox", node.blackbox),
            ];
            let silent = stores.into_iter().filter(|(_, answers)| !answers);
            silent.map(|(store, _)| format!("{store} does not answer on {}", node.name))
        })
        .filter(|silent| !problems.iter().any(|problem| problem.title == *silent))
        .collect();
    let healths = fleet
        .services
        .iter()
        .map(|service| verdict::service(service).0.health);
    let services = healths.fold(Services::default(), |services, health| Services {
        total: services.total + 1,
        ok: services.ok + usize::from(health == Health::Ok),
        unknown: services.unknown + usize::from(health == Health::Unknown),
    });
    Fleet {
        silent,
        problems,
        machines: fleet
            .machines
            .iter()
            .map(|machine| row(fleet, machine))
            .collect(),
        services,
        resolved: fleet
            .alerts
            .iter()
            .filter(|alert| alert.state != AlertState::Firing)
            .count(),
    }
}

fn row(fleet: &Snapshot, machine: &Machine) -> MachineRow {
    let (state, since, volumes, units) = match &machine.state {
        MachineState::Up {
            booted_at,
            volumes,
            units,
            ..
        } => ("up", *booted_at, volumes.as_slice(), units.as_ref()),
        MachineState::Down { since } => ("down", *since, [].as_slice(), None),
        MachineState::Resting { since } => ("resting", *since, [].as_slice(), None),
    };
    MachineRow {
        name: machine.name.clone(),
        health: verdict::machine(machine).health,
        state,
        since,
        vitals: fleet.pulse.machines.get(&machine.name.0).cloned(),
        fullest: volumes
            .iter()
            .max_by(|a, b| a.used.total_cmp(&b.used))
            .cloned(),
        failed_units: units.map(|units| units.failed.len()),
    }
}

fn one_machine(fleet: &Snapshot, machine: &Machine) -> OneMachine {
    let about = |alert: &&Alert| alert.machine.as_ref() == Some(&machine.name);
    let services = fleet
        .services
        .iter()
        .filter(|service| service.machine == machine.name);
    OneMachine {
        machine: machine.clone(),
        verdict: verdict::machine(machine),
        vitals: fleet.pulse.machines.get(&machine.name.0).cloned(),
        services: services
            .map(|service| (service.name.to_string(), verdict::service(service).0))
            .collect(),
        alerts: fleet.alerts.iter().filter(about).cloned().collect(),
    }
}

fn one_service(source: &Source, ask: &Ask, fleet: &Snapshot, service: &Service) -> OneService {
    let id = ServiceId::new(&service.machine.0, &service.name.0);
    let about = |alert: &&Alert| alert.service.as_ref() == Some(&id);
    let units = source
        .registry()
        .service(&id)
        .and_then(|entry| own_units(&id, entry));
    OneService {
        service: service.clone(),
        verdict: verdict::service(service).0,
        latency: fleet.pulse.latency.get(&id.path()).copied(),
        alerts: fleet.alerts.iter().filter(about).cloned().collect(),
        logs: units.map(|_| {
            Suggested::new("logs", &ask.common)
                .word(&id.path())
                .to_string()
        }),
    }
}

impl super::Answer for Answer {
    fn text(&self, zone: &TimeZone) -> String {
        let clock = Clock::new(zone, self.at);
        let told = match &self.told {
            Told::Fleet(fleet) => fleet.text(&clock),
            Told::Machine(machine) => machine.text(&clock),
            Told::Service { services } => services
                .iter()
                .map(|service| service.text(&clock))
                .collect(),
        };
        format!("{}, seen from {}\n{told}", clock.head(), self.node)
    }
}

/// since when, and for how long
fn since(since: Option<Ms>, clock: &Clock) -> [String; 2] {
    let known = since.map(|since| {
        let lasted = Length(clock.now.0 - since.0);
        [clock.near(since), lasted.to_string()]
    });
    known.unwrap_or_default()
}

/// `, since 14:59:30 (42m30s)`, nothing where it is not known
fn lasting(at: Option<Ms>, clock: &Clock) -> String {
    match at {
        Some(_) => {
            let [at, lasted] = since(at, clock);
            format!(" since {at} ({lasted})")
        }
        None => String::new(),
    }
}

fn percent(fraction: f64) -> String {
    format!("{:.0}%", fraction * 100.0)
}

/// `n` in the largest of `units` it holds one of, each `step` times the one
/// before
fn scaled(mut n: f64, step: f64, units: &[&str]) -> String {
    let mut units = units.iter();
    let mut unit = units.next().unwrap_or(&"");
    while n >= step
        && let Some(larger) = units.next()
    {
        n /= step;
        unit = larger;
    }
    match n < 9.95 && n.fract() != 0.0 {
        true => format!("{n:.1} {unit}"),
        false => format!("{n:.0} {unit}"),
    }
}

fn bytes(n: u64) -> String {
    scaled(n as f64, 1024.0, &["B", "KiB", "MiB", "GiB", "TiB"])
}

fn rate(n: f64) -> String {
    scaled(n, 1000.0, &["B/s", "kB/s", "MB/s", "GB/s"])
}

fn alert_rows(alerts: &[Alert], clock: &Clock) -> String {
    match alerts.is_empty() {
        true => "no alerts in the last 24 h\n".to_owned(),
        false => format!("alerts in the last 24 h\n{}", alerts::rows(alerts, clock)),
    }
}

impl Fleet {
    fn text(&self, clock: &Clock) -> String {
        let mut text = self.wrong(clock);
        let head = [
            "machine",
            "state",
            "for",
            "cpu",
            "mem",
            "fullest volume",
            "failed units",
        ];
        let mut rows = vec![head.map(str::to_owned).to_vec()];
        rows.extend(self.machines.iter().map(|machine| {
            let [_, lasted] = since(machine.since, clock);
            let vital = |of: fn(&Vitals) -> Option<f64>| {
                machine
                    .vitals
                    .as_ref()
                    .and_then(of)
                    .map(percent)
                    .unwrap_or_default()
            };
            let fullest = machine.fullest.as_ref();
            vec![
                machine.name.to_string(),
                machine.state.to_owned(),
                lasted,
                vital(|vitals| vitals.cpu),
                vital(|vitals| vitals.mem),
                fullest
                    .map(|volume| format!("{} {}", percent(volume.used), volume.mount))
                    .unwrap_or_default(),
                machine
                    .failed_units
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
            ]
        }));
        text.push_str(&table(&rows, &[2, 3, 4]));
        let Services { total, ok, unknown } = self.services;
        text.push_str(&format!("services: {ok} of {total} ok"));
        if unknown > 0 {
            text.push_str(&format!(", {unknown} not known"));
        }
        text.push('\n');
        if self.resolved > 0 {
            let resolved = count(self.resolved, "alert");
            text.push_str(&format!("{resolved} resolved in the last 24 h\n"));
        }
        text
    }

    fn wrong(&self, clock: &Clock) -> String {
        if self.problems.is_empty() && self.silent.is_empty() {
            return "nothing is wrong\n".to_owned();
        }
        let head = ["health", "since", "for", "problem", "alert"];
        let mut rows = vec![head.map(str::to_owned).to_vec()];
        rows.extend(self.problems.iter().map(|problem| {
            let [began, lasted] = since(problem.since, clock);
            let said = match &problem.place {
                Some(place) => format!("{} ({place})", problem.title),
                None => problem.title.clone(),
            };
            let alert = problem.alert.as_ref().map(ToString::to_string);
            vec![
                word(problem.health),
                began,
                lasted,
                said,
                alert.unwrap_or_default(),
            ]
        }));
        rows.extend(self.silent.iter().map(|silent| {
            let none = String::new;
            vec![word(Health::Warn), none(), none(), silent.clone()]
        }));
        table(&rows, &[2])
    }
}

impl OneMachine {
    fn text(&self, clock: &Clock) -> String {
        let machine = &self.machine;
        let mut text = format!(
            "{}: {}{}\n",
            machine.name,
            self.verdict.say,
            lasting(self.verdict.since, clock)
        );
        let mut about = vec![word(machine.os)];
        if let Some(hardware) = &machine.hardware {
            about.push(hardware.arch.clone());
            about.push(count(hardware.cores as usize, "core"));
            about.push(format!("{} of memory", bytes(hardware.mem_bytes)));
        }
        if !machine.always_on {
            about.push("may be off".to_owned());
        }
        text.push_str(&format!("{}\n", about.join(", ")));
        if let Some(vitals) = &self.vitals {
            let measured = [
                ("cpu", vitals.cpu.map(percent)),
                ("load", vitals.load1.map(|load| format!("{load:.2}"))),
                ("mem", vitals.mem.map(percent)),
                ("swap", vitals.swap.map(percent)),
                ("temp", vitals.temp.map(|temp| format!("{temp:.0} C"))),
                ("in", vitals.rx.map(rate)),
                ("out", vitals.tx.map(rate)),
                ("read", vitals.read.map(rate)),
                ("write", vitals.write.map(rate)),
            ];
            let measured: Vec<String> = measured
                .into_iter()
                .filter_map(|(name, value)| Some(format!("{name} {}", value?)))
                .collect();
            text.push_str(&format!("{}\n", measured.join(", ")));
        }
        if let MachineState::Up { units, volumes, .. } = &machine.state {
            let volumes = volumes.iter().map(|volume| {
                format!(
                    "{} {} of {}",
                    volume.mount,
                    percent(volume.used),
                    bytes(volume.bytes)
                )
            });
            text.push_str(&format!(
                "volumes: {}\n",
                volumes.collect::<Vec<_>>().join(", ")
            ));
            if let Some(units) = units {
                text.push_str(&format!(
                    "units: {} active, {} failed\n",
                    units.active,
                    units.failed.len()
                ));
                for unit in &units.failed {
                    let failed = lasting(unit.since, clock);
                    text.push_str(&format!("  {} failed{failed}\n", unit.name));
                }
            }
        }
        let rows = self.services.iter().map(|(name, verdict)| {
            let [began, lasted] = since(verdict.since, clock);
            vec![
                name.clone(),
                word(verdict.health),
                verdict.say.clone(),
                began,
                lasted,
            ]
        });
        let rows: Vec<_> = rows.collect();
        if !rows.is_empty() {
            let head = ["service", "health", "", "since", "for"];
            let rows: Vec<_> = std::iter::once(head.map(str::to_owned).to_vec())
                .chain(rows)
                .collect();
            text.push_str(&table(&rows, &[4]));
        }
        text.push_str(&alert_rows(&self.alerts, clock));
        text
    }
}

impl OneService {
    fn text(&self, clock: &Clock) -> String {
        let service = &self.service;
        let mut text = format!(
            "{} on {} is {}: {}{}\n",
            service.name,
            service.machine,
            word(self.verdict.health),
            self.verdict.say,
            lasting(self.verdict.since, clock)
        );
        if let Some(unit) = &service.unit {
            let since = lasting(unit.since, clock);
            text.push_str(&format!("unit {} {}{since}\n", unit.name, word(unit.state)));
            if let Some(timer) = &unit.timer {
                let ran = match timer.ran_at {
                    Some(at) => format!("last ran at {}", clock.near(at)),
                    None => "never ran".to_owned(),
                };
                let state = if timer.active { "active" } else { "stopped" };
                text.push_str(&format!("timer {state}, {ran}\n"));
            }
        }
        if let Some(beat) = &service.heartbeat {
            let healthy = match beat.healthy_at {
                Some(at) => format!("healthy at {}", clock.near(at)),
                None => "never seen healthy".to_owned(),
            };
            text.push_str(&format!(
                "heartbeat {} {}, {healthy}, late after {}\n",
                beat.metric,
                word(beat.state),
                Length(beat.within_ms),
            ));
        }
        for probe in &service.probes {
            let nodes = |ok: bool| -> Vec<String> {
                let views = probe.views.iter().filter(|view| view.ok == ok);
                views
                    .map(|view| match ok {
                        true => view.node.to_string(),
                        false => format!("{}{}", view.node, lasting(view.since, clock)),
                    })
                    .collect()
            };
            let mut said = Vec::new();
            match (nodes(true), nodes(false)) {
                (ok, failing) if ok.is_empty() && failing.is_empty() => {
                    said.push("no node says whether it reaches it".to_owned());
                }
                (ok, failing) => {
                    said.extend((!ok.is_empty()).then(|| format!("reached by {}", ok.join(", "))));
                    said.extend(
                        (!failing.is_empty())
                            .then(|| format!("not reached by {}", failing.join(", "))),
                    );
                }
            }
            if let Some(expires) = probe.cert_expires_at {
                let left = Length(expires.0 - clock.now.0);
                said.push(format!("certificate until {} ({left})", clock.day(expires)));
            }
            text.push_str(&format!(
                "{} {} {}\n",
                word(probe.kind),
                probe.target,
                said.join("; ")
            ));
        }
        if let Some(latency) = self.latency {
            text.push_str(&format!("latency {latency:.0} ms\n"));
        }
        text.push_str(&alert_rows(&self.alerts, clock));
        if let Some(logs) = &self.logs {
            text.push_str(&format!("what it writes: {logs}\n"));
        }
        text
    }
}
