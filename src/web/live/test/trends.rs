//! the last day, from made-up answers

use super::Recorded;
use crate::web::{
    live::{
        prometheus::{Range, Sample},
        promql::Named,
        trends::{self, Answers},
    },
    wire::{Hostname, ServiceName},
};

const HALF_HOUR: i64 = 30 * 60_000;

#[test]
fn a_trend_is_the_buckets_that_are_over_and_the_one_going_on() {
    let registry = Recorded::load().registry;
    // twelve minutes into a half hour
    let start = 1_000_000 * HALF_HOUR;
    let now = start + 12 * 60_000;
    assert_eq!(trends::going_on(now), 12 * 60);
    assert_eq!(trends::going_on(start), 5 * 60, "never over nothing");
    let ends = trends::over(now);
    assert_eq!((ends.points, ends.to()), (47, start));

    let labels = |labels: &[(&str, &str)]| {
        let owned = labels.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        owned.collect::<std::collections::BTreeMap<_, _>>()
    };
    // up all day, but for the first bucket, which nothing measured
    let answer = |of: &[(&str, &str)], last: f64| {
        let range = Range {
            labels: labels(of),
            points: ends.times().skip(1).map(|at| (at, Some(1.0))).collect(),
        };
        let sample = Sample {
            labels: labels(of),
            value: last,
        };
        (vec![range], vec![sample])
    };
    let mut answers = Answers::default();
    let mail = [("service", "mail"), ("machine", "oracle-2")];
    let lavalink = [("name", "lavalink.service"), ("machine", "oracle-1")];
    answers
        .0
        .insert(Named::UpShare, answer(&[("machine", "lab")], 0.5));
    answers
        .0
        .insert(Named::ProbeShare, answer(&mail, 0.123_456));
    answers.0.insert(Named::UnitShare, answer(&lavalink, 0.25));

    let trends = trends::build(&registry, &answers, now);
    assert_eq!(trends.from.0, start - 47 * HALF_HOUR);
    let lab = trends
        .machines
        .iter()
        .find(|machine| machine.name == Hostname::from("lab"))
        .unwrap();
    assert_eq!(lab.up.len(), 48);
    assert_eq!(
        (lab.up[0], lab.up[1], lab.up[47]),
        (None, Some(1.0), Some(0.5))
    );
    assert_eq!(lab.cpu, vec![None; 48], "not measured is not zero");

    let up = |name: &str| {
        let name = ServiceName::from(name);
        let mut services = trends.services.iter();
        services.find(|service| service.name == name).unwrap().up[47]
    };
    assert_eq!(up("mail"), Some(0.1235));
    // without probes, its unit speaks for it
    assert_eq!(up("lavalink"), Some(0.25));
}
