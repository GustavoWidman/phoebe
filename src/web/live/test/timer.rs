//! a job on a timer: its unit is inactive between two runs, and a run is
//! often over before a scrape sees it

use serde_json::{Value, json};

use super::Recorded;
use crate::web::{
    live::{
        prometheus::Sample,
        promql::Named,
        registry::{Registry, timer_of},
        snapshot::{Answers, Memory},
    },
    wire::*,
};

const MINUTE: i64 = 60_000;

/// the recorded fleet with jobs on oracle-1 and lab
fn registry() -> Registry {
    let mut fleet: Value = serde_json::from_str(&Recorded::file("fleet.json")).unwrap();
    for (name, machine) in [("sweep", "oracle-1"), ("sweep", "lab"), ("lone", "lab")] {
        fleet["services"].as_array_mut().unwrap().push(json!({
            "name": name,
            "machine": machine,
            "unit": format!("{name}.service"),
            "probes": [],
            "metrics": null,
            "heartbeat": null,
        }));
    }
    Registry::parse(fleet.to_string().as_bytes()).unwrap()
}

fn sample(machine: &str, name: &str, more: &[(&str, &str)], value: f64) -> Sample {
    let labels = [("machine", machine), ("name", name)];
    Sample {
        labels: labels
            .iter()
            .chain(more)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        value,
    }
}

/// a unit `state` on oracle-1, whose timer started it at `ran` ms, or never
fn answers(recorded: &Recorded, at: i64, state: &str, active: bool, ran: i64) -> Answers {
    let mut answers = recorded.answers();
    let unit =
        |machine: &str, name: &str, state: &str| sample(machine, name, &[("state", state)], 1.0);
    answers.insert(
        Named::UnitState,
        at,
        vec![
            unit("oracle-1", "sweep.service", state),
            unit("lab", "sweep.service", "inactive"),
            unit("lab", "lone.service", "inactive"),
        ],
    );
    let timer = |machine: &str, active: bool| {
        let active = f64::from(u8::from(active));
        sample(machine, "sweep.timer", &[("state", "active")], active)
    };
    answers.insert(
        Named::TimerActive,
        at,
        vec![timer("oracle-1", active), timer("lab", false)],
    );
    let ran = ran as f64 / 1_000.0;
    answers.insert(
        Named::TimerRan,
        at,
        vec![
            sample("oracle-1", "sweep.timer", &[], ran),
            sample("lab", "sweep.timer", &[], 0.0),
        ],
    );
    answers
}

fn unit(snapshot: &Snapshot, machine: &str, name: &str) -> UnitStatus {
    let mut services = snapshot.services.iter();
    let service = services.find(|s| s.machine.0 == machine && s.name.0 == name);
    service.unwrap().unit.clone().unwrap()
}

#[test]
fn a_job_waits_since_its_timer_last_ran_it() {
    let recorded = Recorded::load();
    let registry = registry();
    let mut memory = Memory::default();
    let mut tick = |at: i64, ran: i64| {
        let answers = answers(&recorded, at, "inactive", true, ran);
        recorded.tick(&registry, &answers, at, &mut memory)
    };
    let now = recorded.now;
    let waiting = |ran: i64| UnitStatus {
        name: "sweep.service".into(),
        state: UnitState::Inactive,
        since: Some(Ms(ran)),
        timer: Some(Timer {
            active: true,
            ran_at: Some(Ms(ran)),
        }),
    };
    // every scrape found it inactive, and it ran between two of them
    let first = tick(now, now - 10 * MINUTE);
    assert_eq!(
        unit(&first, "oracle-1", "sweep"),
        waiting(now - 10 * MINUTE)
    );
    let ran = now + 5_000;
    let second = tick(now + 15_000, ran);
    assert_eq!(unit(&second, "oracle-1", "sweep"), waiting(ran));

    // the same name on lab has a timer that is stopped and never ran it
    assert_eq!(
        unit(&second, "lab", "sweep").timer,
        Some(Timer {
            active: false,
            ran_at: None
        })
    );
    assert_eq!(unit(&second, "lab", "lone").timer, None);
}

#[test]
fn a_job_that_keeps_failing_failed_the_first_time() {
    let recorded = Recorded::load();
    let registry = registry();
    let mut memory = Memory::default();
    let mut tick = |at: i64, state: &str, ran: i64| {
        let answers = answers(&recorded, at, state, true, ran);
        let snapshot = recorded.tick(&registry, &answers, at, &mut memory);
        unit(&snapshot, "oracle-1", "sweep")
    };
    let now = recorded.now;
    tick(now, "inactive", now - 10 * MINUTE);
    let failed = tick(now + 15_000, "failed", now + 10_000);
    assert_eq!(
        (failed.state, failed.since),
        (UnitState::Failed, Some(Ms(now + 15_000)))
    );
    let again = tick(now + 30_000, "failed", now + 25_000);
    assert_eq!(again.since, failed.since);
    assert_eq!(again.timer.unwrap().ran_at, Some(Ms(now + 25_000)));
}

#[test]
fn a_timer_has_the_name_of_its_unit() {
    assert_eq!(timer_of("sweep.service").as_deref(), Some("sweep.timer"));
    assert_eq!(
        timer_of("sweep@a.service").as_deref(),
        Some("sweep@a.timer")
    );
    assert_eq!(timer_of("org.nixos.sweep"), None);

    let asked = Named::TimerRan.promql(&registry(), "", 60);
    assert!(asked.contains(r"|sweep\\.timer"), "{asked}");
}
