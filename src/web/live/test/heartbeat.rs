//! a service that reports a heartbeat, with a unit and probes or with
//! nothing else, from the registry the module writes to what the snapshot
//! says of it

use serde_json::{Value, json};

use super::Recorded;
use crate::web::{
    grid::Grid,
    live::{
        prometheus::{self, Range, Sample},
        promql::Named,
        registry::Registry,
        snapshot::{Answers, Memory},
        trends,
    },
    wire::*,
};

/// the entry of `name` on `machine` in a registry file
fn listed<'a>(fleet: &'a mut Value, machine: &str, name: &str) -> &'a mut Value {
    fleet["services"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|service| service["name"] == name && service["machine"] == machine)
        .unwrap()
}

/// the recorded fleet with heartbeats: on mail, which has a unit and
/// probes, and on four services that have nothing else, backup on two
/// machines
fn fleet() -> Value {
    let mut fleet: Value = serde_json::from_str(&Recorded::file("fleet.json")).unwrap();
    listed(&mut fleet, "oracle-2", "mail")["heartbeat"] =
        json!({"metric": "mail_queue_healthy_timestamp_seconds", "within": 600});
    for (name, machine) in [
        ("backup", "lab"),
        ("backup", "oracle-1"),
        ("ghost", "altar"),
        ("report", "desktop-nixos"),
    ] {
        fleet["services"].as_array_mut().unwrap().push(json!({
            "name": name,
            "machine": machine,
            "unit": null,
            "probes": [],
            "metrics": null,
            "heartbeat": {"metric": format!("{name}_healthy_timestamp_seconds"), "within": 3600},
        }));
    }
    fleet
}

fn registry() -> Registry {
    Registry::parse(fleet().to_string().as_bytes()).unwrap()
}

#[test]
fn a_service_with_nothing_but_a_heartbeat_is_in_the_registry() {
    let registry = registry();
    let backup = &registry.services[&ServiceId::new("lab", "backup")];
    assert!(backup.unit.is_none() && backup.probes.is_empty());
    let heartbeat = backup.heartbeat.as_ref().unwrap();
    assert_eq!(
        (heartbeat.metric.as_str(), heartbeat.within),
        ("backup_healthy_timestamp_seconds", 3600)
    );
    // a registry written before heartbeats has none
    assert!(
        registry.services[&ServiceId::new("oracle-2", "adguard")]
            .heartbeat
            .is_none()
    );
}

#[test]
fn a_heartbeat_that_is_no_metric_name_is_refused() {
    let mut fleet = fleet();
    listed(&mut fleet, "lab", "backup")["heartbeat"]["metric"] = json!("backup} or vector(1)");
    let error = Registry::parse(fleet.to_string().as_bytes()).unwrap_err();
    assert!(
        format!("{error:#}").contains("is not a metric name"),
        "{error:#}"
    );
}

#[test]
fn a_heartbeat_is_fresh_late_missing_or_unknown() {
    let recorded = Recorded::load();
    let registry = registry();
    let now = recorded.now;
    let mut answers = recorded.answers();
    let gauge = |service: &str, machine: &str, ago_ms: i64| Sample {
        labels: [("service", service), ("machine", machine)]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into(),
        value: (now - ago_ms) as f64 / 1_000.0,
    };
    answers.insert(
        Named::Heartbeat,
        now,
        vec![
            gauge("backup", "lab", 10 * 60_000),
            gauge("mail", "oracle-2", 20 * 60_000),
        ],
    );
    // desktop-nixos is off, so its gauges are unknown, not missing
    let mut up = prometheus::vector(&Recorded::file("prometheus/up.json")).unwrap();
    for sample in &mut up {
        if sample.labels["machine"] == "desktop-nixos" {
            sample.value = 0.0;
        }
    }
    answers.insert(Named::Up, now, up);

    let snapshot = recorded.tick(&registry, &answers, now, &mut Memory::default());
    let heartbeat = |machine: &str, name: &str| {
        let service = snapshot
            .services
            .iter()
            .find(|service| service.name.0 == name && service.machine.0 == machine)
            .unwrap();
        service.heartbeat.clone().unwrap()
    };
    assert_eq!(
        heartbeat("lab", "backup"),
        Heartbeat {
            metric: "backup_healthy_timestamp_seconds".into(),
            within_ms: 3_600_000,
            state: HeartbeatState::Fresh,
            healthy_at: Some(Ms(now - 10 * 60_000)),
        }
    );
    // backup's gauge on lab is not backup's on oracle-1
    assert_eq!(
        heartbeat("oracle-1", "backup").state,
        HeartbeatState::Missing
    );
    assert_eq!(heartbeat("oracle-2", "mail").state, HeartbeatState::Late);
    assert_eq!(heartbeat("altar", "ghost").state, HeartbeatState::Missing);
    assert_eq!(heartbeat("altar", "ghost").healthy_at, None);
    assert_eq!(
        heartbeat("desktop-nixos", "report").state,
        HeartbeatState::Unknown
    );

    // mail keeps its unit and probes beside it
    let mail = snapshot
        .services
        .iter()
        .find(|service| service.name.0 == "mail")
        .unwrap();
    assert!(mail.unit.is_some() && mail.probes.len() == 3);

    // a prometheus that does not answer leaves every heartbeat unknown
    let snapshot = recorded.tick(&registry, &Answers::default(), now, &mut Memory::default());
    assert!(
        snapshot
            .services
            .iter()
            .filter_map(|service| service.heartbeat.as_ref())
            .all(|heartbeat| heartbeat.state == HeartbeatState::Unknown)
    );
}

#[test]
fn a_service_with_nothing_but_a_heartbeat_has_a_history() {
    let at = Grid {
        from: 60_000,
        step: 60_000,
        points: 1,
    };
    let share = |name: &str, machine: &str, value: f64| Range {
        labels: [("service", name), ("machine", machine)]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into(),
        points: vec![(at.from, Some(value))],
    };
    let answers = trends::Answers::from([
        (
            Named::BeatShare,
            vec![
                share("mail", "oracle-2", 0.25),
                share("backup", "lab", 0.5),
                share("backup", "oracle-1", 1.0),
            ],
        ),
        (Named::ProbeShare, vec![share("mail", "oracle-2", 0.75)]),
    ]);
    let trends = trends::build(&registry(), &answers, &at);
    let up = |name: &str, machine: &str| {
        let mut services = trends.services.iter();
        let service = services
            .find(|service| service.name.0 == name && service.machine.0 == machine)
            .unwrap();
        service.up[0]
    };
    assert_eq!(up("backup", "lab"), Some(0.5));
    assert_eq!(up("backup", "oracle-1"), Some(1.0));
    // what probes tell comes first
    assert_eq!(up("mail", "oracle-2"), Some(0.75));
}
