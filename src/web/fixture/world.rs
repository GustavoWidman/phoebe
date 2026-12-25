//! the story at one moment, in the shapes the web app reads

use std::collections::BTreeMap;

use super::{
    fleet::{self, MACHINES, MachineSpec, NODES, SERVED_BY, SERVICES, ServiceSpec},
    story::{
        self, DAY, HISTORY, INCIDENTS, Incident, MINUTE, Presence, STEP, cert_expiry, latency,
        presence, reach,
    },
};
use crate::web::{
    grid::{Buckets, Grid, Unit, median},
    query::{ChartsQuery, Refusal},
    wire::*,
};

pub fn snapshot(at: i64) -> Snapshot {
    let mut firing: Vec<&Incident> = visible(at)
        .filter(|incident| incident.resolved_at().is_none_or(|resolved| at < resolved))
        .collect();
    firing.sort_by_key(|incident| std::cmp::Reverse(incident.starts_at()));
    let mut resolved: Vec<&Incident> = visible(at)
        .filter(|incident| {
            incident
                .resolved_at()
                .is_some_and(|resolved| resolved <= at && at - resolved < DAY)
        })
        .collect();
    resolved.sort_by_key(|incident| std::cmp::Reverse(incident.resolved_at()));

    Snapshot {
        schema: SCHEMA,
        served_by: Hostname::from(SERVED_BY),
        nodes: NODES
            .iter()
            .map(|node| Node {
                name: Hostname::from(*node),
                prometheus: true,
                loki: story::loki_up(node, at),
                alertmanager: true,
                blackbox: true,
            })
            .collect(),
        machines: MACHINES.iter().map(|spec| machine(spec, at)).collect(),
        // by name, then by machine, as a node's registry lists them
        services: {
            let mut services: Vec<Service> =
                SERVICES.iter().map(|spec| service(spec, at)).collect();
            services.sort_by(|a, b| (&a.name, &a.machine).cmp(&(&b.name, &b.machine)));
            services
        },
        alerts: firing
            .into_iter()
            .chain(resolved)
            .map(|incident| alert(incident, at))
            .collect(),
        pulse: pulse(at),
    }
}

fn pulse(at: i64) -> Pulse {
    Pulse {
        at: Ms(at),
        machines: MACHINES
            .iter()
            .filter(|spec| story::up(spec, at))
            .map(|spec| (spec.name.to_owned(), vitals(spec, at)))
            .collect(),
        latency: SERVICES
            .iter()
            .filter_map(|spec| {
                let id = ServiceId::new(spec.machine, spec.name);
                Some((id.path(), typical(spec, at)?))
            })
            .collect(),
    }
}

fn vitals(spec: &MachineSpec, at: i64) -> Vitals {
    let value = |metric, line: usize| story::metric(spec, metric, at).get(line).copied();
    Vitals {
        cpu: value(Metric::Cpu, 0),
        mem: value(Metric::Mem, 0),
        disk: value(Metric::Disk, 0),
        swap: value(Metric::Swap, 0),
        load1: value(Metric::Load, 0),
        rx: value(Metric::Net, 0),
        tx: value(Metric::Net, 1),
        read: value(Metric::Io, 0),
        write: value(Metric::Io, 1),
        temp: value(Metric::Temp, 0),
    }
}

/// `/`, as full as the disk metric says, then the others
fn volumes(spec: &MachineSpec, at: i64) -> Vec<Volume> {
    let root = story::metric(spec, Metric::Disk, at)[0];
    std::iter::once(("/", spec.disk_gb, (root * 1_000.0).round() / 1_000.0))
        .chain(spec.volumes.iter().copied())
        .map(|(mount, gigabytes, used)| Volume {
            mount: mount.into(),
            bytes: gigabytes * 1_000_000_000,
            used,
        })
        .collect()
}

fn machine(spec: &MachineSpec, at: i64) -> Machine {
    let state = match presence(spec, at) {
        Presence::Up { since, booted } => {
            let failed: Vec<FailedUnit> = SERVICES
                .iter()
                .filter(|service| service.machine == spec.name)
                .filter_map(|service| {
                    let (state, since) = story::unit(service, booted, at);
                    (state == UnitState::Failed).then(|| FailedUnit {
                        name: service.unit.unwrap_or_default().into(),
                        since: Some(Ms(since)),
                    })
                })
                .collect();
            MachineState::Up {
                since: Some(Ms(since)),
                booted_at: Some(Ms(booted)),
                units: Some(Units {
                    active: spec.units - failed.len() as u32,
                    failed,
                }),
                volumes: volumes(spec, at),
            }
        }
        Presence::Away { since } => {
            let since = Some(Ms(since));
            match spec.always_on {
                true => MachineState::Down { since },
                false => MachineState::Resting { since },
            }
        }
    };
    Machine {
        name: Hostname::from(spec.name),
        os: spec.os,
        always_on: spec.always_on,
        hardware: Some(Hardware {
            arch: spec.arch.into(),
            cores: spec.cores,
            mem_bytes: spec.mem_gib << 30,
            disk_bytes: spec.disk_gb * 1_000_000_000,
        }),
        state,
    }
}

fn service(spec: &ServiceSpec, at: i64) -> Service {
    let host = fleet::machine(spec.machine).expect("every service's machine is in the registry");
    let unit = spec.unit.map(|name| match presence(host, at) {
        Presence::Up { booted, .. } => {
            let (state, since) = story::unit(spec, booted, at);
            UnitStatus {
                name: name.into(),
                state,
                since: Some(Ms(since)),
            }
        }
        Presence::Away { .. } => UnitStatus {
            name: name.into(),
            state: UnitState::Unknown,
            since: None,
        },
    });
    let probes = spec
        .probes
        .iter()
        .map(|probe| Probe {
            kind: probe.kind,
            target: probe.target.into(),
            tls: probe.certified(),
            cert_expires_at: cert_expiry(probe, at).map(Ms),
            views: NODES
                .iter()
                .map(|node| {
                    let (ok, since) = reach(probe, node, at);
                    ProbeView {
                        node: Hostname::from(*node),
                        ok,
                        since: Some(Ms(since)),
                    }
                })
                .collect(),
        })
        .collect();
    let heartbeat = spec.heartbeat.as_ref().map(|beat| {
        let (state, healthy_at) = match presence(host, at) {
            Presence::Up { .. } => (
                HeartbeatState::Fresh,
                Some(Ms(at.div_euclid(beat.every_ms) * beat.every_ms)),
            ),
            Presence::Away { .. } => (HeartbeatState::Unknown, None),
        };
        Heartbeat {
            metric: beat.metric.into(),
            within_ms: beat.within_ms,
            state,
            healthy_at,
        }
    });
    Service {
        name: ServiceName::from(spec.name),
        machine: Hostname::from(spec.machine),
        unit,
        probes,
        heartbeat,
    }
}

/// the incidents an alertmanager knows of at `at`: every one that fired
fn visible(at: i64) -> impl Iterator<Item = &'static Incident> {
    INCIDENTS
        .iter()
        .filter(move |incident| incident.starts_at() <= at)
}

fn alert(incident: &Incident, at: i64) -> Alert {
    let resolved = incident.resolved_at().filter(|resolved| *resolved <= at);
    let seen_by = incident
        .seen()
        .filter(|seen| seen.firing <= at)
        .filter(|seen| resolved.is_some() || seen.resolved.is_none_or(|gone| at < gone))
        .map(|seen| Hostname::from(seen.node))
        .collect();
    // its summary as last evaluated while it fired
    let evaluated = incident
        .cleared
        .map_or(at, |cleared| at.min(story::next_step(cleared) - STEP));

    let mut labels: BTreeMap<String, String> = incident
        .labels
        .iter()
        .map(|(key, value)| ((*key).into(), (*value).into()))
        .collect();
    labels.insert("alertname".into(), incident.rule.into());
    let severity = match incident.severity {
        Severity::Page => "page",
        Severity::Info => "info",
    };
    labels.insert("severity".into(), severity.into());
    if let Some(machine) = incident.machine {
        labels.insert("machine".into(), machine.into());
    }
    if let Some(service) = incident.service {
        labels.insert("service".into(), service.into());
    }

    Alert {
        id: fingerprint(&labels),
        rule: incident.rule.into(),
        severity: incident.severity,
        state: match resolved {
            Some(at) => AlertState::Resolved { at: Ms(at) },
            None => AlertState::Firing,
        },
        starts_at: Ms(incident.starts_at()),
        machine: incident.machine.map(Hostname::from),
        service: incident
            .service
            .zip(incident.machine)
            .map(|(name, machine)| ServiceId::new(machine, name)),
        summary: (incident.summary)(evaluated),
        seen_by,
        labels,
    }
}

/// an alert's identity, from its labels alone, as alertmanager's is
fn fingerprint(labels: &BTreeMap<String, String>) -> AlertId {
    // FNV-1a over the sorted labels
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (key, value) in labels {
        for byte in key.bytes().chain([0xff]).chain(value.bytes()).chain([0xff]) {
            hash = (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    AlertId(format!("{hash:016x}"))
}

/// alerts that fired within `range` before `at`, or still fire, newest first
pub fn alerts(range: i64, at: i64) -> Vec<Alert> {
    let mut incidents: Vec<&Incident> = visible(at)
        .filter(|incident| {
            incident
                .resolved_at()
                .is_none_or(|resolved| resolved >= at - range)
        })
        .collect();
    incidents.sort_by_key(|incident| std::cmp::Reverse(incident.starts_at()));
    incidents
        .into_iter()
        .map(|incident| alert(incident, at))
        .collect()
}

pub fn alert_detail(id: &AlertId, at: i64) -> Result<AlertDetail, Refusal> {
    let (incident, alert) = visible(at)
        .map(|incident| (incident, alert(incident, at)))
        .find(|(_, alert)| alert.id == *id)
        .ok_or_else(|| Refusal::Missing(format!("no alert {id}")))?;

    let mut timeline: Vec<TimelineEntry> = Vec::new();
    for seen in incident.seen() {
        let node = Hostname::from(seen.node);
        timeline.push(TimelineEntry::Pending {
            at: Ms(seen.pending),
            node: node.clone(),
        });
        timeline.push(TimelineEntry::Firing {
            at: Ms(seen.firing),
            node: node.clone(),
        });
        if let Some(resolved) = seen.resolved {
            timeline.push(TimelineEntry::Resolved {
                at: Ms(resolved),
                node,
            });
        }
    }
    if let Some((by, notified, resolution)) = incident.notified() {
        let by = Hostname::from(by);
        timeline.push(TimelineEntry::Notified {
            at: Ms(notified),
            by: by.clone(),
            resolved: false,
        });
        if let Some(resolution) = resolution {
            timeline.push(TimelineEntry::Notified {
                at: Ms(resolution),
                by,
                resolved: true,
            });
        }
    }
    timeline.retain(|entry| entry_at(entry) <= at);
    timeline.sort_by_key(entry_at);

    let chart = incident.chart.map(|metric| {
        let machine = incident.machine.unwrap_or_default();
        let of = match metric {
            Metric::Latency => Subject::Service(ServiceId::new(
                machine,
                incident.service.unwrap_or_default(),
            )),
            _ => Subject::Machine(Hostname::from(machine)),
        };
        let to = incident
            .resolved_at()
            .map_or(at, |resolved| at.min(resolved + story::HOUR));
        let from = (incident.starts_at() - story::HOUR).max(to - HISTORY);
        draw(&of, Some(metric), Grid::between(from, to))
    });

    Ok(AlertDetail {
        alert,
        timeline,
        chart: chart.transpose()?,
    })
}

fn entry_at(entry: &TimelineEntry) -> i64 {
    match entry {
        TimelineEntry::Pending { at, .. }
        | TimelineEntry::Firing { at, .. }
        | TimelineEntry::Resolved { at, .. }
        | TimelineEntry::Notified { at, .. } => at.0,
    }
}

const MACHINE: [(Metric, &[&str]); 8] = [
    (Metric::Cpu, &["cpu"]),
    (Metric::Mem, &["mem"]),
    (Metric::Swap, &["swap"]),
    (Metric::Disk, &["disk"]),
    (Metric::Load, &["load"]),
    (Metric::Net, &["rx", "tx"]),
    (Metric::Io, &["read", "write"]),
    (Metric::Temp, &["temp"]),
];

const FLEET: [Metric; 5] = [
    Metric::Cpu,
    Metric::Mem,
    Metric::Disk,
    Metric::Load,
    Metric::Net,
];

pub fn charts(query: &ChartsQuery, at: i64) -> Result<Charts, Refusal> {
    draw(&query.of, None, query.window.grid(at)?)
}

/// every chart of `of` on `grid`, or the one of `metric`
fn draw(of: &Subject, metric: Option<Metric>, grid: Grid) -> Result<Charts, Refusal> {
    let line = |name: &str, value: &dyn Fn(i64) -> Option<f64>| Line {
        name: name.into(),
        values: grid.times().map(value).collect(),
        failing: Vec::new(),
    };
    let mut charts: Vec<Chart> = match of {
        Subject::Fleet => FLEET
            .into_iter()
            .map(|metric| Chart {
                metric,
                lines: MACHINES
                    .iter()
                    .map(|spec| line(spec.name, &|t| total(spec, metric, t)))
                    .collect(),
            })
            .collect(),
        Subject::Machine(name) => {
            let spec = fleet::machine(&name.0)
                .ok_or_else(|| Refusal::Missing(format!("no machine {name}")))?;
            MACHINE
                .into_iter()
                .map(|(metric, names)| {
                    let value = |i: usize, t| {
                        let up = story::up(spec, t);
                        up.then(|| story::metric(spec, metric, t).get(i).copied())?
                    };
                    Chart {
                        metric,
                        lines: names
                            .iter()
                            .enumerate()
                            .map(|(i, name)| line(name, &|t| value(i, t)))
                            .collect(),
                    }
                })
                .collect()
        }
        Subject::Service(id) => {
            let spec =
                fleet::service(id).ok_or_else(|| Refusal::Missing(format!("no service {id}")))?;
            let lines = NODES
                .iter()
                .filter(|_| !spec.probes.is_empty())
                .map(|node| {
                    let line = line(node, &|t| slowest(spec, node, t));
                    let failed: Vec<bool> = line.values.iter().map(Option::is_none).collect();
                    Line {
                        failing: grid.spans(&failed),
                        ..line
                    }
                })
                .collect();
            vec![Chart {
                metric: Metric::Latency,
                lines,
            }]
        }
    };
    charts.retain(|chart| {
        metric.is_none_or(|metric| chart.metric == metric)
            && chart
                .lines
                .iter()
                .any(|line| !line.failing.is_empty() || line.values.iter().any(Option::is_some))
    });
    Ok(Charts {
        of: of.clone(),
        from: Ms(grid.from),
        step_ms: grid.step,
        points: grid.points as u32,
        charts,
    })
}

/// a machine's metric, its lines added up, while it is up
fn total(spec: &MachineSpec, metric: Metric, at: i64) -> Option<f64> {
    story::up(spec, at).then(|| story::metric(spec, metric, at).iter().sum())
}

/// the slowest of a service's probes from `node`, unless one fails
fn slowest(spec: &ServiceSpec, node: &str, at: i64) -> Option<f64> {
    if spec.probes.is_empty() {
        return None;
    }
    (0..spec.probes.len())
        .map(|index| latency(spec, index, node, at))
        .try_fold(0.0_f64, |slowest, latency| Some(slowest.max(latency?)))
}

/// the median of [slowest] across the nodes that reach the service
fn typical(spec: &ServiceSpec, at: i64) -> Option<f64> {
    let reached = NODES.iter().filter_map(|node| slowest(spec, node, at));
    median(reached.collect()).map(|ms| Unit::Millis.round(ms))
}

pub fn trends(at: i64) -> Trends {
    let from = Buckets::from(at);
    // the mean of `value` over each bucket, a minute at a time, up to now
    let mean = |unit: Unit, value: &dyn Fn(i64) -> Option<f64>| -> Vec<Option<f64>> {
        (0..Buckets::COUNT as i64)
            .map(|i| from + i * Buckets::STEP)
            .map(|start| {
                let values: Vec<f64> = (0..Buckets::STEP / MINUTE)
                    .map(|minute| start + minute * MINUTE)
                    .take_while(|t| *t <= at)
                    .filter_map(value)
                    .collect();
                (!values.is_empty())
                    .then(|| unit.round(values.iter().sum::<f64>() / values.len() as f64))
            })
            .collect()
    };
    let share = |held: bool| Some(if held { 1.0 } else { 0.0 });
    let mut services: Vec<ServiceTrend> = SERVICES
        .iter()
        .map(|spec| {
            let host = fleet::machine(spec.machine).expect("a service's machine is in the fleet");
            let up = |t| match (spec.probes, spec.unit) {
                ([], None) => None,
                ([], Some(_)) => match presence(host, t) {
                    Presence::Up { booted, .. } => {
                        share(story::unit(spec, booted, t).0 == UnitState::Active)
                    }
                    Presence::Away { .. } => None,
                },
                (probes, _) => {
                    let runs = probes
                        .iter()
                        .flat_map(|probe| NODES.iter().map(move |node| reach(probe, node, t).0));
                    let succeeded = runs.filter(|ok| *ok).count();
                    Some(succeeded as f64 / (probes.len() * NODES.len()) as f64)
                }
            };
            ServiceTrend {
                name: ServiceName::from(spec.name),
                machine: Hostname::from(spec.machine),
                up: mean(Unit::Fraction, &up),
                latency: mean(Unit::Millis, &|t| typical(spec, t)),
            }
        })
        .collect();
    services.sort_by(|a, b| (&a.name, &a.machine).cmp(&(&b.name, &b.machine)));
    Trends {
        from: Ms(from),
        step_ms: Buckets::STEP,
        machines: MACHINES
            .iter()
            .map(|spec| MachineTrend {
                name: Hostname::from(spec.name),
                up: mean(Unit::Fraction, &|t| share(story::up(spec, t))),
                cpu: mean(Unit::Fraction, &|t| total(spec, Metric::Cpu, t)),
                mem: mean(Unit::Fraction, &|t| total(spec, Metric::Mem, t)),
                net: mean(Unit::Bytes, &|t| total(spec, Metric::Net, t)),
            })
            .collect(),
        services,
    }
}
