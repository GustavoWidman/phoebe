//! the last day of every machine and service, from one answer per metric

use std::collections::BTreeMap;

use super::{
    prometheus::{Labels, Range, Sample},
    promql::Named,
    registry::Registry,
};
use crate::web::{
    grid::{Buckets, Grid, Unit},
    wire::{MachineTrend, Ms, ServiceTrend, Trends},
};

/// the series trends are made of
pub const SERIES: [Named; 7] = [
    Named::UpShare,
    Named::Cpu,
    Named::Mem,
    Named::Net,
    Named::ProbeShare,
    Named::UnitShare,
    Named::ServiceLatency,
];

/// the shortest stretch the bucket still going on is measured over, so that
/// one that just began has a value
const SHORTEST: i64 = 5 * 60_000;

/// the ends of the buckets that are over at `now`; a point on it covers the
/// bucket before it
pub fn over(now: i64) -> Grid {
    Grid {
        from: Buckets::from(now) + Buckets::STEP,
        step: Buckets::STEP,
        points: Buckets::COUNT - 1,
    }
}

/// how many seconds of the bucket still going on there are to measure
pub fn going_on(now: i64) -> u64 {
    (now.rem_euclid(Buckets::STEP).max(SHORTEST) / 1_000) as u64
}

/// what prometheus answered to each of [SERIES]: over the buckets that are
/// over, and now for the one still going on
#[derive(Clone, Debug, Default)]
pub struct Answers(pub BTreeMap<Named, (Vec<Range>, Vec<Sample>)>);

impl Answers {
    /// the buckets of the series whose labels hold every `(name, value)`
    fn buckets(
        &self,
        series: Named,
        labels: &[(&str, &str)],
        now: i64,
        unit: Unit,
    ) -> Vec<Option<f64>> {
        let on = |of: &Labels| {
            labels
                .iter()
                .all(|(name, value)| of.get(*name).map(String::as_str) == Some(value))
        };
        let answer = self.0.get(&series);
        let range = answer.and_then(|(ranges, _)| ranges.iter().find(|range| on(&range.labels)));
        let mut buckets = super::charts::values(range, &over(now), unit);
        buckets.push(
            answer
                .and_then(|(_, samples)| samples.iter().find(|sample| on(&sample.labels)))
                .map(|sample| unit.round(sample.value)),
        );
        buckets
    }
}

/// the trends at `now`, from what was answered then
pub fn build(registry: &Registry, answers: &Answers, now: i64) -> Trends {
    Trends {
        from: Ms(Buckets::from(now)),
        step_ms: Buckets::STEP,
        machines: registry
            .machines
            .keys()
            .map(|name| {
                let buckets =
                    |series, unit| answers.buckets(series, &[("machine", &name.0)], now, unit);
                MachineTrend {
                    name: name.clone(),
                    up: buckets(Named::UpShare, Unit::Fraction),
                    cpu: buckets(Named::Cpu, Unit::Fraction),
                    mem: buckets(Named::Mem, Unit::Fraction),
                    net: buckets(Named::Net, Unit::Bytes),
                }
            })
            .collect(),
        services: registry
            .services
            .iter()
            .map(|(id, entry)| {
                let machine = ("machine", id.machine.0.as_str());
                let on = [("service", id.name.0.as_str()), machine];
                let up = match (&entry.unit, entry.probes.is_empty()) {
                    (_, false) => answers.buckets(Named::ProbeShare, &on, now, Unit::Fraction),
                    (Some(unit), true) => {
                        let on = [("name", unit.as_str()), machine];
                        answers.buckets(Named::UnitShare, &on, now, Unit::Fraction)
                    }
                    (None, true) => vec![None; Buckets::COUNT],
                };
                ServiceTrend {
                    name: id.name.clone(),
                    machine: id.machine.clone(),
                    up,
                    latency: answers.buckets(Named::ServiceLatency, &on, now, Unit::Millis),
                }
            })
            .collect(),
    }
}
