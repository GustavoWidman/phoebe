//! every machine's measures and every service's checks over a stretch of
//! time, from one answer per metric

use std::collections::BTreeMap;

use super::{
    prometheus::Range,
    promql::Named,
    registry::{Registry, ServiceEntry},
};
use crate::web::{
    grid::{Grid, Unit},
    wire::{MachineTrend, Ms, ServiceTrend, Trends},
};

pub const SERIES: [Named; 15] = [
    Named::UpShare,
    Named::Cpu,
    Named::Mem,
    Named::Disk,
    Named::Swap,
    Named::Load,
    Named::Temp,
    Named::Rx,
    Named::Tx,
    Named::Read,
    Named::Write,
    Named::ProbeShare,
    Named::UnitShare,
    Named::BeatShare,
    Named::ServiceLatency,
];

/// what was answered to each of [SERIES] on one grid
pub type Answers = BTreeMap<Named, Vec<Range>>;

pub fn build(registry: &Registry, answers: &Answers, grid: &Grid) -> Trends {
    let values = |series: Named, on: &[(&str, &str)], unit: Unit| {
        let ranges = answers.get(&series).into_iter().flatten();
        let ranges = ranges.filter(|range| {
            on.iter()
                .all(|(name, value)| range.labels.get(*name).map(String::as_str) == Some(value))
        });
        values(ranges, grid, unit)
    };
    Trends {
        from: Ms(grid.from),
        step_ms: grid.step,
        points: grid.points as u32,
        machines: registry
            .machines
            .keys()
            .map(|name| {
                let of = |series, unit| values(series, &[("machine", &name.0)], unit);
                MachineTrend {
                    name: name.clone(),
                    up: of(Named::UpShare, Unit::Fraction),
                    cpu: of(Named::Cpu, Unit::Fraction),
                    mem: of(Named::Mem, Unit::Fraction),
                    disk: of(Named::Disk, Unit::Fraction),
                    swap: of(Named::Swap, Unit::Fraction),
                    load: of(Named::Load, Unit::Load),
                    temp: of(Named::Temp, Unit::Celsius),
                    rx: of(Named::Rx, Unit::Bytes),
                    tx: of(Named::Tx, Unit::Bytes),
                    read: of(Named::Read, Unit::Bytes),
                    write: of(Named::Write, Unit::Bytes),
                }
            })
            .collect(),
        services: registry
            .services
            .iter()
            .map(|(id, entry)| {
                let machine = ("machine", id.machine.0.as_str());
                let on = [("service", id.name.0.as_str()), machine];
                let up = match entry {
                    entry if !entry.probes.is_empty() => {
                        values(Named::ProbeShare, &on, Unit::Fraction)
                    }
                    ServiceEntry {
                        heartbeat: Some(_), ..
                    } => values(Named::BeatShare, &on, Unit::Fraction),
                    ServiceEntry {
                        unit: Some(unit), ..
                    } => {
                        let on = [("name", unit.as_str()), machine];
                        values(Named::UnitShare, &on, Unit::Fraction)
                    }
                    _ => vec![None; grid.points],
                };
                ServiceTrend {
                    name: id.name.clone(),
                    machine: id.machine.clone(),
                    up,
                    latency: values(Named::ServiceLatency, &on, Unit::Millis),
                }
            })
            .collect(),
    }
}

/// the values of one measure on the grid, unset where nothing was measured.
/// it is in several ranges where a label it does not go by changed, such as
/// the device a disk is
pub fn values<'a>(
    ranges: impl Iterator<Item = &'a Range>,
    grid: &Grid,
    unit: Unit,
) -> Vec<Option<f64>> {
    let mut values = vec![None; grid.points];
    for (at, value) in ranges.flat_map(|range| &range.points) {
        if let (Some(index), Some(value)) = (grid.index(*at), value) {
            values[index].get_or_insert(unit.round(*value));
        }
    }
    values
}
