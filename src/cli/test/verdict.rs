//! what is wrong with a fleet, pinned from both ends: `contract/problems.json`
//! holds fleets with what this says of them, and
//! `web/src/lib/derive/problems.test.ts` holds the web app to it

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    cli::verdict::{self, Health, Problem, Verdict},
    web::wire::*,
};

const PROBLEMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/contract/problems.json");

#[derive(Serialize)]
struct Case {
    name: &'static str,
    fleet: Snapshot,
    /// of each machine of the fleet, and of each service
    machines: Vec<Verdict>,
    services: Vec<Titled>,
    problems: Vec<Said>,
}

#[derive(Serialize)]
struct Titled {
    #[serde(flatten)]
    verdict: Verdict,
    title: String,
}

/// a [Problem] as both sides tell it
#[derive(Serialize)]
struct Said {
    health: Health,
    title: String,
    r#where: Option<Hostname>,
    since: Option<Ms>,
}

fn case(
    name: &'static str,
    machines: Vec<Machine>,
    services: Vec<Service>,
    alerts: Vec<Alert>,
) -> Case {
    let fleet = Snapshot {
        schema: SCHEMA,
        served_by: "lab".into(),
        nodes: Vec::new(),
        machines,
        services,
        alerts,
        pulse: Pulse {
            at: Ms(1_000),
            machines: BTreeMap::new(),
            latency: BTreeMap::new(),
        },
    };
    let said = |problem: Problem| Said {
        health: problem.health,
        title: problem.title,
        r#where: problem.place,
        since: problem.since,
    };
    let titled = |service| {
        let (verdict, title) = verdict::service(service);
        Titled { verdict, title }
    };
    Case {
        name,
        machines: fleet.machines.iter().map(verdict::machine).collect(),
        services: fleet.services.iter().map(titled).collect(),
        problems: verdict::problems(&fleet).into_iter().map(said).collect(),
        fleet,
    }
}

fn machine(name: &str, state: MachineState) -> Machine {
    Machine {
        name: name.into(),
        os: Os::NixOs,
        always_on: !matches!(state, MachineState::Resting { .. }),
        hardware: None,
        state,
    }
}

fn up(failed: &[(&str, Option<i64>)]) -> MachineState {
    let failed = failed.iter().map(|(name, since)| FailedUnit {
        name: (*name).into(),
        since: since.map(Ms),
    });
    MachineState::Up {
        since: Some(Ms(2)),
        booted_at: Some(Ms(1)),
        units: Some(Units {
            active: 9,
            failed: failed.collect(),
        }),
        volumes: Vec::new(),
    }
}

fn service(name: &str) -> Service {
    Service {
        name: name.into(),
        machine: "lab".into(),
        unit: None,
        probes: Vec::new(),
        heartbeat: None,
    }
}

/// `service` with a unit that entered `state` at 5
fn runs(service: Service, state: UnitState) -> Service {
    Service {
        unit: Some(UnitStatus {
            name: format!("{}.service", service.name),
            state,
            since: Some(Ms(5)),
            timer: None,
        }),
        ..service
    }
}

/// `service` as a job, whose unit has a timer that is active or not
fn timed(mut service: Service, active: bool) -> Service {
    if let Some(unit) = &mut service.unit {
        unit.timer = Some(Timer {
            active,
            ran_at: Some(Ms(4)),
        });
    }
    service
}

/// `service` with one more probe, which each node passes or fails since then
fn probed(mut service: Service, views: &[(&str, bool, Option<i64>)]) -> Service {
    let views = views.iter().map(|(node, ok, since)| ProbeView {
        node: (*node).into(),
        ok: *ok,
        since: since.map(Ms),
    });
    service.probes.push(Probe {
        kind: ProbeKind::Http,
        target: "https://web.example".into(),
        tls: false,
        cert_expires_at: None,
        views: views.collect(),
    });
    service
}

fn beats(service: Service, state: HeartbeatState) -> Service {
    Service {
        heartbeat: Some(Heartbeat {
            metric: "healthy".into(),
            within_ms: 60_000,
            state,
            healthy_at: (state != HeartbeatState::Missing).then_some(Ms(7)),
        }),
        ..service
    }
}

/// an alert of `rule` that fires since `at`, about what its labels name
fn alert(rule: &str, at: i64, severity: Severity, labels: &[(&str, &str)]) -> Alert {
    let labels: BTreeMap<String, String> = labels
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let machine = labels.get("machine").map(|name| name.as_str());
    let service = labels.get("service").map(|name| name.as_str());
    Alert {
        id: AlertId::new(&Fingerprint::of(&labels), Ms(at)),
        rule: rule.into(),
        severity,
        state: AlertState::Firing,
        starts_at: Ms(at),
        machine: machine.map(Hostname::from),
        service: machine
            .zip(service)
            .map(|(on, name)| ServiceId::new(on, name)),
        summary: String::new(),
        seen_by: Vec::new(),
        labels,
    }
}

fn cases() -> Vec<Case> {
    use HeartbeatState::{Fresh, Late, Missing, Unknown as Unread};
    use Severity::{Info, Page};
    use UnitState::{Activating, Active, Failed, Inactive, Unknown};

    let resolved = Alert {
        state: AlertState::Resolved { at: Ms(60) },
        ..alert("MachineDown", 50, Page, &[("machine", "lab")])
    };
    let reached: [(&str, bool, Option<i64>); 2] = [("altar", true, None), ("lab", true, None)];
    vec![
        case(
            "nothing",
            vec![
                machine("lab", up(&[])),
                machine("desk", MachineState::Resting { since: Some(Ms(3)) }),
                machine(
                    "unmeasured",
                    MachineState::Up {
                        since: None,
                        booted_at: None,
                        units: None,
                        volumes: Vec::new(),
                    },
                ),
            ],
            vec![runs(service("web"), Active), service("bare")],
            vec![resolved],
        ),
        case(
            "a unit in each state, on its own, on a timer and behind a probe",
            Vec::new(),
            [Active, Activating, Inactive, Failed, Unknown]
                .into_iter()
                .flat_map(|state| {
                    [
                        runs(service("web"), state),
                        timed(runs(service("job"), state), true),
                        timed(runs(service("halted"), state), false),
                        probed(runs(service("site"), state), &reached),
                    ]
                })
                .collect(),
            Vec::new(),
        ),
        case(
            "a heartbeat in each state, with a unit and without",
            Vec::new(),
            [Fresh, Late, Missing, Unread]
                .into_iter()
                .flat_map(|state| {
                    [
                        beats(service("backup"), state),
                        beats(runs(service("sync"), Active), state),
                        beats(probed(service("site"), &reached), state),
                    ]
                })
                .collect(),
            Vec::new(),
        ),
        case(
            "probes that nodes fail",
            Vec::new(),
            vec![
                probed(
                    service("one"),
                    &[("altar", true, None), ("lab", false, Some(20))],
                ),
                probed(
                    service("most"),
                    &[
                        ("altar", false, Some(12)),
                        ("east", false, None),
                        ("lab", true, Some(3)),
                        ("west", false, Some(11)),
                    ],
                ),
                probed(
                    service("all"),
                    &[("altar", false, None), ("lab", false, None)],
                ),
                // a node that fails one probe of two does not reach it
                probed(
                    probed(
                        service("half"),
                        &[("altar", true, None), ("lab", false, Some(9))],
                    ),
                    &[("altar", false, Some(8)), ("lab", false, Some(6))],
                ),
                probed(service("unseen"), &[]),
                beats(probed(service("both"), &[("altar", false, Some(1))]), Late),
            ],
            Vec::new(),
        ),
        case(
            "a machine that is down, before its alert",
            vec![machine(
                "lab",
                MachineState::Down {
                    since: Some(Ms(40)),
                },
            )],
            vec![
                probed(service("web"), &[("altar", false, Some(41))]),
                probed(
                    service("half"),
                    &[("altar", false, Some(42)), ("east", true, None)],
                ),
                runs(service("job"), Unknown),
            ],
            Vec::new(),
        ),
        case(
            "a machine that is down, and its alert",
            vec![
                machine("lab", MachineState::Down { since: None }),
                machine("altar", MachineState::Down { since: None }),
            ],
            Vec::new(),
            vec![alert("MachineDown", 50, Page, &[("machine", "lab")])],
        ),
        case(
            "units that failed, with an alert, as a service and neither",
            vec![
                machine(
                    "lab",
                    up(&[
                        ("told.service", Some(30)),
                        ("web.service", Some(31)),
                        ("backup.service", None),
                    ]),
                ),
                machine("altar", up(&[("told.service", Some(32))])),
            ],
            vec![runs(service("web"), Failed)],
            vec![alert(
                "UnitFailed",
                33,
                Info,
                &[("machine", "lab"), ("name", "told.service")],
            )],
        ),
        case(
            "a service whose alert says it, on that machine alone",
            Vec::new(),
            vec![
                runs(service("web"), Failed),
                Service {
                    machine: "altar".into(),
                    ..runs(service("web"), Failed)
                },
            ],
            vec![alert(
                "ServiceUnreachable",
                70,
                Page,
                &[("machine", "lab"), ("service", "web")],
            )],
        ),
        case(
            "an alert that fires twice for one thing",
            Vec::new(),
            Vec::new(),
            ["http", "tcp"]
                .map(|kind| {
                    let about = [("machine", "lab"), ("service", "web"), ("kind", kind)];
                    alert("ServiceUnreachable", 70, Page, &about)
                })
                .into(),
        ),
        case(
            "every rule, with what it is about and without",
            Vec::new(),
            Vec::new(),
            [
                ("UnitFailed", "name", "web.service"),
                ("MachineDown", "", ""),
                ("ServiceUnreachable", "service", "web"),
                (
                    "CertExpiring",
                    "target",
                    "https://web.example:8443/health?deep",
                ),
                ("CertExpiring", "target", "mail.example:993"),
                ("DiskAlmostFull", "mountpoint", "/srv"),
                ("DiskFillingFast", "mountpoint", "/"),
                ("NodeUnhealthy", "job", "loki"),
                ("LogsBacklog", "", ""),
                ("ServiceStale", "service", "backup"),
                ("SomethingNew", "", ""),
            ]
            .into_iter()
            .enumerate()
            .flat_map(|(at, (rule, name, value))| {
                let at = 100 + at as i64;
                let about = [("machine", "lab"), (name, value)];
                let about = about.map(|(name, value)| match name {
                    "" => ("kind", rule),
                    name => (name, value),
                });
                [
                    alert(rule, at, Page, &about),
                    alert(rule, at, Info, &about[..1]),
                    alert(rule, at, Info, &[("kind", rule)]),
                    // a service of no machine is no service of the registry
                    alert(rule, at, Info, &about[1..]),
                ]
            })
            .collect(),
        ),
    ]
}

#[test]
fn the_web_app_and_the_commands_say_the_same_is_wrong() {
    let mut said = serde_json::to_string_pretty(&cases()).unwrap();
    said.push('\n');
    if std::env::var_os("PHOEBE_BLESS").is_some() {
        std::fs::write(PROBLEMS, &said).unwrap();
        return;
    }
    let pinned = std::fs::read_to_string(PROBLEMS).unwrap_or_default();
    assert!(
        pinned == said,
        "{PROBLEMS} is not what src/cli/verdict.rs says; rewrite it with `PHOEBE_BLESS=1 cargo test cli::`"
    );
}
