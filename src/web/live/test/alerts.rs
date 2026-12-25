//! what fired when, from made-up answers of several nodes

use crate::web::{
    live::{
        alertmanager::ClusterAlert,
        alerts::{EVALUATION, Memory, REMEMBERED},
        prometheus::{Labels, Range},
    },
    wire::{Alert, AlertId, AlertState, Fingerprint, Hostname, Ms},
};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const NOW: i64 = 1_800_000_000_000;

fn labels() -> Labels {
    [("alertname", "UnitFailed"), ("machine", "lab")]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into()
}

/// what a node answers that fired the alert over each of `spans`, in minutes
/// before [NOW]
fn fired(spans: &[(i64, i64)]) -> Vec<Range> {
    let mut labels = labels();
    labels.insert("__name__".into(), "ALERTS".into());
    labels.insert("alertstate".into(), "firing".into());
    let points = spans.iter().flat_map(|(from, to)| {
        let (from, to) = (NOW - from * MINUTE, NOW - to * MINUTE);
        (0..=(to - from) / EVALUATION).map(move |n| (from + n * EVALUATION, Some(1.0)))
    });
    let points = points.collect();
    vec![Range { labels, points }]
}

fn cluster(minutes_ago: i64) -> ClusterAlert {
    ClusterAlert {
        fingerprint: Fingerprint::of(&labels()),
        labels: labels(),
        annotations: [("summary".to_owned(), "it failed".to_owned())].into(),
        starts_at: Ms(NOW - minutes_ago * MINUTE),
        ends_at: Ms(NOW + 4 * MINUTE),
    }
}

/// a firing as minutes before [NOW]: when it began and, once over, ended
fn when(alert: &Alert) -> (i64, Option<i64>) {
    let ago = |at: Ms| (NOW - at.0).div_euclid(MINUTE);
    let ended = match alert.state {
        AlertState::Firing => None,
        AlertState::Resolved { at } => Some(ago(Ms(at.0 - EVALUATION))),
    };
    (ago(alert.starts_at), ended)
}

fn node(name: &str) -> Hostname {
    Hostname::from(name)
}

#[test]
fn every_firing_is_an_alert_of_its_own() {
    let mut memory = Memory::default();
    memory.learn(&node("lab"), NOW, &fired(&[(600, 540), (120, 90), (30, 0)]));
    memory.learn_cluster(NOW, vec![cluster(30)]);
    let list = memory.list(NOW, DAY);
    let firings: Vec<_> = list.iter().map(when).collect();
    assert_eq!(firings, [(30, None), (120, Some(90)), (600, Some(540))]);

    // only those that ended within the range
    assert_eq!(memory.list(NOW, 2 * HOUR).len(), 2);

    // each is found again by its id, and by one a few seconds off; the
    // fingerprint alone is the latest
    let alert = Fingerprint::of(&labels());
    for firing in &list {
        assert_eq!(firing.id.find(list.clone()).as_ref(), Some(firing));
        let near = AlertId::new(&alert, Ms(firing.starts_at.0 + 9_000));
        assert_eq!(near.find(list.clone()).as_ref(), Some(firing));
    }
    let latest = AlertId(alert.0.clone()).find(list.clone());
    assert_eq!(latest.as_ref(), Some(&list[0]));
    assert_eq!(AlertId::from("0-1").find(list), None);
}

#[test]
fn a_short_break_does_not_end_a_firing() {
    let mut memory = Memory::default();
    memory.learn(&node("lab"), NOW, &fired(&[(90, 60), (56, 40), (30, 20)]));
    let list = memory.list(NOW, DAY);
    let firings: Vec<_> = list.iter().map(when).collect();
    assert_eq!(firings, [(30, Some(20)), (90, Some(40))]);
}

#[test]
fn what_one_node_missed_the_others_tell() {
    let mut memory = Memory::default();
    // lab was off for a while in the middle, and altar at the start
    memory.learn(&node("lab"), NOW, &fired(&[(300, 250), (200, 100)]));
    memory.learn(&node("altar"), NOW, &fired(&[(260, 100)]));
    memory.learn(&node("oracle-1"), NOW, &fired(&[(20, 10)]));
    let list = memory.list(NOW, DAY);
    let firings: Vec<_> = list.iter().map(when).collect();
    assert_eq!(firings, [(20, Some(10)), (300, Some(100))]);
    assert_eq!(list[0].seen_by, [node("oracle-1")]);
    assert_eq!(list[1].seen_by, [node("altar"), node("lab")]);
}

#[test]
fn an_alert_fires_while_the_cluster_or_a_node_that_answers_says_so() {
    let mut memory = Memory::default();
    memory.learn(&node("lab"), NOW, &fired(&[(10, 0)]));
    memory.learn(&node("altar"), NOW, &[]);
    // the cluster has not heard of it yet
    let list = memory.list(NOW, DAY);
    assert_eq!(when(&list[0]), (10, None));
    assert_eq!(list[0].seen_by, [node("lab")]);

    // lab falls silent, and altar goes on saying nothing fires
    let later = NOW + 5 * MINUTE;
    memory.learn(&node("altar"), later, &[]);
    let list = memory.list(later, DAY);
    assert_eq!(when(&list[0]), (10, Some(0)));

    // the cluster tells of one that no node's answer shows
    memory.learn_cluster(later, vec![cluster(-3)]);
    let firings: Vec<_> = memory.list(later, DAY).iter().map(when).collect();
    assert_eq!(firings, [(10, None)], "it fired moments before");
    // and what it said long ago counts no more
    let silent = later + 2 * MINUTE;
    let firings: Vec<_> = memory.list(silent, DAY).iter().map(when).collect();
    assert_eq!(firings, [(10, Some(0))]);
}

#[test]
fn a_node_is_only_asked_for_what_it_did_not_tell() {
    let mut memory = Memory::default();
    let lab = node("lab");
    assert_eq!(memory.missing(&lab, NOW), (REMEMBERED / 1_000) as u64);
    memory.learn(&lab, NOW, &fired(&[(10, 0)]));
    assert_eq!(memory.missing(&lab, NOW + 15_000), 75);

    // told twice, it is the same firing
    let before = memory.list(NOW, DAY);
    memory.learn(&lab, NOW, &fired(&[(1, 0)]));
    assert_eq!(memory.list(NOW, DAY), before);

    // and what is older than anyone asks about is dropped
    memory.learn(&lab, NOW + REMEMBERED + HOUR, &[]);
    assert_eq!(memory.list(NOW + REMEMBERED + HOUR, 2 * REMEMBERED), []);
}

#[test]
fn each_firing_keeps_what_it_said() {
    let mut memory = Memory::default();
    let alert = Fingerprint::of(&labels());
    assert_eq!(memory.unexplained(NOW), None);
    memory.learn(&node("lab"), NOW, &fired(&[(600, 540), (120, 90), (30, 0)]));
    memory.learn_cluster(NOW, vec![cluster(30)]);
    let said = |memory: &Memory| -> Vec<String> {
        let list = memory.list(NOW, DAY).into_iter();
        list.map(|alert| alert.summary).collect()
    };
    let lost = "UnitFailed on lab";
    assert_eq!(said(&memory), ["it failed", lost, lost]);

    let ago = |minutes: i64| NOW - minutes * MINUTE;
    memory.learn_summary(&alert, ago(599), "it broke".into());
    memory.learn_summary(&alert, ago(85), "it is well".into());
    assert_eq!(said(&memory), ["it failed", "it is well", "it broke"]);
}

#[test]
fn a_firing_that_lacks_its_summary_is_looked_for_once() {
    let mut memory = Memory::default();
    memory.learn(&node("lab"), NOW, &fired(&[(600, 540), (120, 90)]));
    assert_eq!(memory.unexplained(NOW), Some(NOW - 600 * MINUTE));
    assert_eq!(memory.unexplained(NOW + MINUTE), None);
    // one that fires is told of by the cluster, and looked for once it ends
    memory.learn(&node("lab"), NOW, &fired(&[(3, 0)]));
    assert_eq!(memory.unexplained(NOW + 2 * MINUTE), None);
    let began = NOW - 3 * MINUTE;
    assert_eq!(memory.unexplained(NOW + 10 * MINUTE), Some(began));
}
