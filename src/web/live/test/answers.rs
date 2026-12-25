//! what the real fleet answered, as the web app reads it

use std::collections::{BTreeMap, HashMap};

use super::Recorded;
use crate::web::{
    grid::Grid,
    live::{
        alertmanager,
        alerts::{self, NoticeLine, Sources},
        charts, logs, loki,
        prometheus::{self, Labels},
    },
    query::LogQuery,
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
    let [alert] = snapshot.alerts.as_slice() else {
        panic!("{:?}", snapshot.alerts);
    };
    assert_eq!(alert.id, AlertId::from("ae8ac1acc2b4edb0"));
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
        assert_eq!(alerts::fingerprint(&alert.labels), alert.fingerprint);
    }
}

#[test]
fn a_resolved_alert_keeps_its_episode_and_who_fired_it() {
    let recorded = Recorded::load();
    let history = prometheus::matrix(&Recorded::file("prometheus/history.json")).unwrap();
    let episodes = alerts::episodes(&history, recorded.history_step);
    let (id, episode) = episodes.iter().next().unwrap();
    // it fired, resolved for a while, and fired again: the episode is the
    // latest stretch alone
    let first = history[0].points[0].0;
    assert!(episode.first - first > 3_600_000, "{episode:?}");

    // were the cluster silent and the alert gone a while, it lists as
    // resolved, seen by those that fired it
    let later = episode.last + 3_600_000;
    let seen = BTreeMap::from([(
        Hostname::from("lab"),
        alerts::Seen {
            firing: Default::default(),
            fired: [id.clone()].into(),
        },
    )]);
    let list = alerts::list(&Sources {
        now: later,
        range: Recorded::DAY,
        firing: Some(&[]),
        episodes: &episodes,
        step: recorded.history_step,
        seen: &seen,
        summaries: &HashMap::from([(id.clone(), "it failed".to_owned())]),
    });
    let [alert] = list.as_slice() else {
        panic!("{list:?}");
    };
    assert_eq!(
        alert.state,
        AlertState::Resolved {
            at: Ms(episode.last + alerts::EVALUATION)
        }
    );
    assert_eq!(
        (alert.summary.as_str(), alert.seen_by.as_slice()),
        ("it failed", &[Hostname::from("lab")][..])
    );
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
fn a_journal_line_takes_the_level_it_writes() {
    let entries = loki::streams(&Recorded::file("loki/journal.json")).unwrap();
    assert!(!entries.is_empty());
    let lines: Vec<LogLine> = entries.iter().map(loki::Entry::log_line).collect();
    for line in &lines {
        assert_eq!(
            (line.machine.0.as_str(), line.unit.as_str()),
            ("lab", "loki.service")
        );
    }
    // the journal files loki's `level=warn` at info
    let warned = lines
        .iter()
        .find(|line| line.text.starts_with("level=warn"))
        .unwrap();
    assert_eq!(warned.level, Level::Warn);
}

#[test]
fn a_darwin_line_is_its_file_without_its_colors() {
    let entries = loki::streams(&Recorded::file("loki/files.json")).unwrap();
    assert!(!entries.is_empty());
    for line in entries.iter().map(loki::Entry::log_line) {
        assert_eq!(line.unit, "/var/log/coeusd.log");
        assert!(!line.text.contains('\u{1b}'), "{:?}", line.text);
    }
    let info = entries
        .iter()
        .map(loki::Entry::log_line)
        .find(|line| line.text.contains(" INFO "))
        .unwrap();
    assert_eq!(info.level, Level::Info);
}

#[test]
fn a_tails_batch_is_oldest_first() {
    let entries = loki::tailed(&Recorded::file("loki/tail.json")).unwrap();
    assert!(entries.len() > 1);
    let lines = logs::batch(entries, 5);
    assert_eq!(lines.len(), 5);
    assert!(lines.windows(2).all(|pair| pair[0].at <= pair[1].at));
}

/// the one chart of `of` whose series answered `answers`
fn chart(of: &Subject, metric: Metric, answers: &[Vec<prometheus::Range>], grid: &Grid) -> Chart {
    let registry = Recorded::load().registry;
    let (plans, _) = charts::plans(&registry, of).unwrap();
    let plan = plans.iter().find(|plan| plan.metric == metric).unwrap();
    plan.chart(&registry, answers, grid).unwrap()
}

/// the grid a recorded range was asked on
fn grid_of(ranges: &[prometheus::Range]) -> Grid {
    let times: Vec<i64> = ranges[0].points.iter().map(|(at, _)| *at).collect();
    Grid {
        from: times[0],
        step: times[1] - times[0],
        points: times.len(),
    }
}

#[test]
fn a_chart_is_its_answer_on_the_grid() {
    let ranges = prometheus::matrix(&Recorded::file("charts/cpu.json")).unwrap();
    let grid = grid_of(&ranges);
    let lab = Subject::Machine("lab".into());
    let cpu = chart(&lab, Metric::Cpu, std::slice::from_ref(&ranges), &grid);
    assert_eq!(cpu.lines[0].name, "cpu");
    assert_eq!(cpu.lines[0].values.len(), grid.points);
    assert!(
        cpu.lines[0]
            .values
            .iter()
            .all(|value| value.is_some_and(|value| (0.0..=1.0).contains(&value)))
    );

    // the fleet's has a line per machine, empty for one with no answer
    let fleet = chart(&Subject::Fleet, Metric::Cpu, &[ranges], &grid);
    let measured: Vec<(&str, bool)> = fleet
        .lines
        .iter()
        .map(|line| (line.name.as_str(), line.values.iter().any(Option::is_some)))
        .collect();
    assert_eq!(measured.len(), 6);
    assert!(measured.iter().all(|(name, any)| *any == (*name == "lab")));

    let latency = prometheus::matrix(&Recorded::file("charts/latency.json")).unwrap();
    let grid = grid_of(&latency);
    let mail = Subject::Service(ServiceId::new("oracle-2", "mail"));
    let latency = chart(&mail, Metric::Latency, &[latency, Vec::new()], &grid);
    let nodes: Vec<&str> = latency
        .lines
        .iter()
        .map(|line| line.name.as_str())
        .collect();
    assert_eq!(nodes, ["altar", "lab", "oracle-1", "oracle-2"]);
    assert!(latency.lines.iter().all(|line| line.failing.is_empty()));
}

#[test]
fn a_chart_with_nothing_to_show_is_left_out() {
    let registry = Recorded::load().registry;
    let lab = Subject::Machine("lab".into());
    let (plans, on) = charts::plans(&registry, &lab).unwrap();
    assert_eq!(on, r#"machine="lab""#);
    let grid = Grid {
        from: 0,
        step: 15_000,
        points: 3,
    };
    for plan in plans {
        let nothing = vec![Vec::new(); plan.series.len()];
        assert_eq!(plan.chart(&registry, &nothing, &grid), None);
    }
}

#[test]
fn a_failing_probe_is_told_apart_from_no_data() {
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
    let mail = Subject::Service(ServiceId::new("oracle-2", "mail"));
    let latency = chart(&mail, Metric::Latency, &[Vec::new(), failed], &grid);
    let failing = |node: &str| {
        let line = latency.lines.iter().find(|line| line.name == node);
        line.unwrap().failing.clone()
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
        alert: AlertId::from("ae8ac1acc2b4edb0"),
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

/// a log query, its service as `<machine>/<name>`
fn query(machine: Option<&str>, service: Option<&str>, q: Option<&str>) -> LogQuery {
    LogQuery {
        machine: machine.map(Hostname::from),
        unit: None,
        service: service.map(|path| ServiceId::parse(path).unwrap()),
        q: q.map(str::to_owned),
    }
}

#[test]
fn a_log_query_is_one_logql() {
    let registry = Recorded::load().registry;
    let logql = |machine, service, q| logs::logql(&registry, &query(machine, service, q));
    assert_eq!(logql(None, None, None).unwrap(), r#"{machine=~".+"}"#);
    assert_eq!(
        logql(None, Some("oracle-1/heimdall"), None).unwrap(),
        r#"{machine="oracle-1", unit="heimdall.service"}"#
    );
    assert_eq!(
        logql(None, Some("oracle-2/tailscale-proxy"), Some("a.b")).unwrap(),
        r#"{machine=~".+"} |~ "(?i)(tailscale\\.r3dlust\\.com)" |~ "(?i)a\\.b""#
    );
    assert_eq!(
        logql(Some("lab"), Some("oracle-1/heimdall"), None),
        Err(crate::web::query::Refusal::Invalid(
            "heimdall on oracle-1 does not run on lab".into()
        ))
    );
    // heimdall runs on oracle-1 alone
    assert_eq!(
        logql(None, Some("oracle-2/heimdall"), None),
        Err(crate::web::query::Refusal::Missing(
            "no service heimdall on oracle-2".into()
        ))
    );
    assert!(logql(Some("nope"), None, None).is_err());
    assert_eq!(
        logs::notices(&registry, Some(&AlertId::from("ab"))),
        [
            r#"{unit="phoebe-web.service"} |= "notice {\"alert\":\"ab\"""#,
            r#"{file="/var/log/phoebe-web.log"} |= "notice {\"alert\":\"ab\"""#,
        ]
    );
}

fn entry(ns: i64, line: &str) -> loki::Entry {
    loki::Entry {
        ns,
        labels: Labels::from([("machine".into(), "lab".into())]),
        line: line.into(),
    }
}

/// lines that share a nanosecond split across pages without one lost or shown twice
#[test]
fn a_page_ends_between_lines_of_the_same_moment() {
    let lines = [
        entry(3, "c"),
        entry(2, "b1"),
        entry(2, "b2"),
        entry(2, "b3"),
        entry(1, "a"),
    ];
    let first = logs::page(lines.to_vec(), None, 2);
    assert_eq!(
        first
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        ["c", "b1"]
    );
    let before = logs::Cursor::parse(first.before.as_deref().unwrap()).unwrap();
    // loki answers the next page up to and including that moment
    let rest: Vec<_> = lines
        .iter()
        .filter(|e| e.ns <= before.ns)
        .cloned()
        .collect();
    let second = logs::page(rest.clone(), Some(before), 2);
    assert_eq!(
        second
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        ["b2", "b3"]
    );
    let before = logs::Cursor::parse(second.before.as_deref().unwrap()).unwrap();
    let third = logs::page(rest, Some(before), 2);
    assert_eq!(
        third
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        ["a"]
    );
    assert_eq!(third.before, None);
}
