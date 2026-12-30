//! what the real fleet answered, as the web app reads it

use super::Recorded;
use crate::web::{
    grid::Grid,
    live::{
        alertmanager,
        alerts::{self, NoticeLine},
        latency,
        prometheus::{self, Labels},
    },
    wire::*,
};

fn units(machine: &Machine) -> &Units {
    match &machine.state {
        MachineState::Up {
            units: Some(units), ..
        } => units,
        other => panic!("{} is {other:?}", machine.name),
    }
}

#[test]
fn every_machine_of_the_recorded_fleet_is_up_with_its_hardware() {
    let recorded = Recorded::load();
    let snapshot = recorded.snapshot();

    let names: Vec<&str> = snapshot
        .machines
        .iter()
        .map(|m| m.name.0.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "altar",
            "desktop-nixos",
            "lab",
            "laptop-mac",
            "oracle-1",
            "oracle-2"
        ]
    );
    for machine in &snapshot.machines {
        let vitals = &snapshot.pulse.machines[&machine.name.0];
        for fraction in [vitals.cpu, vitals.mem, vitals.disk] {
            assert!(
                fraction.is_some_and(|fraction| (0.0..=1.0).contains(&fraction)),
                "{}: {vitals:?}",
                machine.name
            );
        }
        assert!(units(machine).active > 0, "{} runs no units", machine.name);
        let hardware = machine.hardware.as_ref().expect("hardware");
        assert!(["aarch64", "x86_64"].contains(&hardware.arch.as_str()));
        assert!(
            hardware.cores > 0 && hardware.mem_bytes > 1 << 30 && hardware.disk_bytes > 1 << 30
        );
    }
    assert!(
        snapshot
            .nodes
            .iter()
            .all(|node| node.prometheus && node.loki && node.alertmanager && node.blackbox)
    );
    assert_eq!(snapshot.served_by, Hostname::from("altar"));
}

/// oracle's idle counters run faster than the clock, which made one minus
/// the idle rate negative
#[test]
fn a_virtual_machine_works_a_fraction_of_its_cpu() {
    let snapshot = Recorded::load().snapshot();
    let vitals = &snapshot.pulse.machines["oracle-1"];
    assert!(
        vitals.cpu.is_some_and(|cpu| cpu > 0.0 && cpu < 0.5),
        "{vitals:?}"
    );
}

#[test]
fn every_probe_is_seen_from_every_node() {
    let recorded = Recorded::load();
    let snapshot = recorded.snapshot();
    let probes: Vec<&Probe> = snapshot.services.iter().flat_map(|s| &s.probes).collect();
    assert_eq!(probes.len(), 19);
    for probe in probes {
        let nodes: Vec<&Hostname> = probe.views.iter().map(|view| &view.node).collect();
        assert_eq!(
            nodes,
            recorded.registry.nodes.iter().collect::<Vec<_>>(),
            "{}",
            probe.target
        );
        for view in &probe.views {
            assert!(view.ok, "{}: {view:?}", probe.target);
            assert!(view.since.is_some_and(|since| since.0 <= recorded.now));
        }
        let certified = probe.target.starts_with("https://") || probe.tls;
        if probe.target.starts_with("https://") {
            assert!(probe.cert_expires_at.is_some(), "{}", probe.target);
        }
        assert!(
            certified || probe.cert_expires_at.is_none(),
            "{}",
            probe.target
        );
    }
}

#[test]
fn every_service_unit_is_active_since_it_last_started() {
    let recorded = Recorded::load();
    for service in recorded.snapshot().services {
        let Some(unit) = service.unit else {
            continue;
        };
        assert_eq!(unit.state, UnitState::Active, "{}", service.name);
        assert!(unit.since.is_some_and(|since| since.0 < recorded.now));
    }
}

/// laptop-mac's niks3 upload job failed, which only launchd's reporter says
#[test]
fn a_failed_launchd_job_fails_from_when_its_alert_went_pending() {
    let snapshot = Recorded::load().snapshot();
    let laptop = snapshot
        .machines
        .iter()
        .find(|machine| machine.name.0 == "laptop-mac")
        .unwrap();
    assert_eq!(
        units(laptop).failed,
        [FailedUnit {
            name: "org.nixos.niks3-auto-upload".into(),
            since: Some(Ms(1_795_627_721_000)),
        }]
    );
}

#[test]
fn the_firing_alert_is_the_clusters_and_every_node_sees_it() {
    let recorded = Recorded::load();
    let snapshot = recorded.snapshot();
    // it fired, stopped for a while and fired again
    let [alert, before] = snapshot.alerts.as_slice() else {
        panic!("{:?}", snapshot.alerts);
    };
    assert!(matches!(before.state, AlertState::Resolved { at } if at < alert.starts_at));
    assert_eq!(before.id.alert(), alert.id.alert());
    assert_eq!(alert.id.alert(), Fingerprint::from("ae8ac1acc2b4edb0"));
    assert_eq!(alert.state, AlertState::Firing);
    assert_eq!(alert.severity, Severity::Info);
    assert_eq!(
        alert.summary,
        "org.nixos.niks3-auto-upload failed on laptop-mac"
    );
    assert_eq!(alert.machine, Some(Hostname::from("laptop-mac")));
    assert_eq!(alert.seen_by, recorded.registry.nodes);
}

/// what the cluster fingerprints, phoebe fingerprints the same from the
/// labels alone, so this node's ALERTS name the cluster's alerts
#[test]
fn an_alerts_fingerprint_is_alertmanagers() {
    let body = Recorded::file("alertmanager/alerts.json");
    let cluster = alertmanager::firing(&body, 0).unwrap();
    assert!(!cluster.is_empty());
    for alert in cluster {
        assert_eq!(Fingerprint::of(&alert.labels), alert.fingerprint);
    }
}

fn kinds(timeline: &[TimelineEntry]) -> Vec<&'static str> {
    timeline
        .iter()
        .map(|entry| match entry {
            TimelineEntry::Pending { .. } => "pending",
            TimelineEntry::Firing { .. } => "firing",
            TimelineEntry::Resolved { .. } => "resolved",
            TimelineEntry::Notified { .. } => "notified",
        })
        .collect()
}

/// the recorded alert fired, resolved and fired again within the range its
/// timeline is asked over
#[test]
fn a_timeline_is_each_nodes_pending_firing_and_resolved_of_its_episode() {
    let recorded = Recorded::load();
    let history = prometheus::matrix(&Recorded::file("prometheus/timeline.json")).unwrap();
    let node = Hostname::from("altar");
    let timeline =
        |since| alerts::timeline(&node, &history, since, recorded.now, alerts::EVALUATION);
    assert_eq!(
        kinds(&timeline(0)),
        ["firing", "resolved", "pending", "firing"]
    );
    let TimelineEntry::Firing { at: fired, .. } = timeline(0)[3].clone() else {
        panic!("not firing");
    };
    assert_eq!(kinds(&timeline(fired.0)), ["pending", "firing"]);
}

#[test]
fn a_timeline_has_the_pushes_of_its_episode_alone() {
    let notice = |at: i64, resolved: bool, delivered: usize| {
        let notice = NoticeLine {
            alert: "4e542aa810d468f4".into(),
            resolved,
            rule: "MachineDown".into(),
            summary: "lab is down".into(),
            devices: 2,
            delivered,
        };
        (Hostname::from("altar"), at, notice)
    };
    // it fired at 10 and at 100, and no device took the second push of that
    let notices = [
        notice(11, false, 2),
        notice(60, true, 2),
        notice(101, false, 1),
        notice(102, false, 0),
        notice(200, true, 2),
    ];
    let pushed = |since| -> Vec<(i64, bool)> {
        alerts::pushes(notices.to_vec(), since)
            .into_iter()
            .map(|entry| match entry {
                TimelineEntry::Notified { at, resolved, .. } => (at.0, resolved),
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(pushed(100), [(101, false), (200, true)]);
    assert_eq!(pushed(10).first(), Some(&(11, false)));
}

#[test]
fn a_latency_is_its_answer_on_the_grid() {
    let registry = Recorded::load().registry;
    let ranges = prometheus::matrix(&Recorded::file("charts/latency.json")).unwrap();
    let times: Vec<i64> = ranges[0].points.iter().map(|(at, _)| *at).collect();
    let grid = Grid {
        from: times[0],
        step: times[1] - times[0],
        points: times.len(),
    };
    let on = |machine, name| registry.service(&ServiceId::new(machine, name)).unwrap();
    let mail = on("oracle-2", "mail");
    let latency = latency::build(&registry, mail, [ranges, Vec::new()], &grid);
    let nodes: Vec<&str> = latency.nodes.iter().map(|on| on.node.0.as_str()).collect();
    assert_eq!(nodes, ["altar", "lab", "oracle-1", "oracle-2"]);
    for node in &latency.nodes {
        assert_eq!(node.values.len(), grid.points);
        assert!(node.values.iter().any(Option::is_some) && node.failing.is_empty());
    }

    let unprobed = on("oracle-1", "lavalink");
    let latency = latency::build(&registry, unprobed, Default::default(), &grid);
    assert_eq!(latency.nodes, []);
}

#[test]
fn a_failing_probe_is_told_apart_from_no_data() {
    let registry = Recorded::load().registry;
    let grid = Grid {
        from: 60_000,
        step: 60_000,
        points: 8,
    };
    let prober = |node: &str, failed: &[i64]| prometheus::Range {
        labels: Labels::from([("prober".to_owned(), node.to_owned())]),
        points: failed.iter().map(|k| (k * 60_000, Some(0.0))).collect(),
    };
    // lab fails at minutes 3 and 4, oracle-1 at 8; minutes nothing measured
    // at all are not failures, so they make no span
    let failed = vec![prober("lab", &[3, 4]), prober("oracle-1", &[8])];
    let mail = registry.service(&ServiceId::new("oracle-2", "mail"));
    let latency = latency::build(&registry, mail.unwrap(), [Vec::new(), failed], &grid);
    let failing = |node: &str| {
        let on = latency.nodes.iter().find(|on| on.node.0 == node);
        on.unwrap().failing.clone()
    };
    let minute = |k: i64| Ms(k * 60_000);

    assert_eq!(
        failing("lab"),
        [(minute(2), minute(5))],
        "from the last point before to the first after, as the line's gap runs"
    );
    assert_eq!(failing("oracle-1"), [(minute(7), minute(8))]);
    assert_eq!(failing("altar"), []);
}

#[test]
fn a_notice_line_is_found_wherever_the_logger_put_it() {
    let notice = NoticeLine {
        alert: Fingerprint::from("ae8ac1acc2b4edb0"),
        resolved: false,
        rule: "UnitFailed".into(),
        summary: "lavalink failed on oracle-1".into(),
        devices: 1,
        delivered: 1,
    };
    let logged = format!(
        "[2026-11-25T18:00:00Z INFO  phoebe::web::live::hook] {}",
        notice.text()
    );
    assert_eq!(NoticeLine::find(&logged), Some(notice));
    assert_eq!(NoticeLine::find("notice of something else"), None);
}
