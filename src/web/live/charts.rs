//! every chart of one subject: which series each is, and its answers as
//! lines on the chart's grid

use std::collections::BTreeMap;

use super::{
    prometheus::Range,
    promql::{Named, matcher},
    registry::Registry,
};
use crate::web::{
    grid::{Grid, Unit},
    query::Refusal,
    wire::{Chart, Line, Metric, Subject},
};

/// one chart, before it is asked for
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub metric: Metric,
    /// the series its lines come from, each asked once
    pub series: &'static [Named],
    lines: Lines,
}

#[derive(Clone, Copy, Debug)]
enum Lines {
    /// one per series, by these names
    Named(&'static [&'static str]),
    /// one per machine, of the one series
    Machines,
    /// one per node that probes, of the first series; the second is where
    /// it fails
    Nodes,
}

const MACHINE: [Plan; 8] = {
    const fn plan(
        metric: Metric,
        names: &'static [&'static str],
        series: &'static [Named],
    ) -> Plan {
        Plan {
            metric,
            series,
            lines: Lines::Named(names),
        }
    }
    [
        plan(Metric::Cpu, &["cpu"], &[Named::Cpu]),
        plan(Metric::Mem, &["mem"], &[Named::Mem]),
        plan(Metric::Swap, &["swap"], &[Named::Swap]),
        plan(Metric::Disk, &["disk"], &[Named::Disk]),
        plan(Metric::Load, &["load"], &[Named::Load]),
        plan(Metric::Net, &["rx", "tx"], &[Named::Rx, Named::Tx]),
        plan(Metric::Io, &["read", "write"], &[Named::Read, Named::Write]),
        plan(Metric::Temp, &["temp"], &[Named::Temp]),
    ]
};

const FLEET: [Plan; 5] = {
    const fn plan(metric: Metric, series: &'static [Named]) -> Plan {
        Plan {
            metric,
            series,
            lines: Lines::Machines,
        }
    }
    [
        plan(Metric::Cpu, &[Named::Cpu]),
        plan(Metric::Mem, &[Named::Mem]),
        plan(Metric::Disk, &[Named::Disk]),
        plan(Metric::Load, &[Named::Load]),
        plan(Metric::Net, &[Named::Net]),
    ]
};

const SERVICE: Plan = Plan {
    metric: Metric::Latency,
    series: &[Named::Latency, Named::Failing],
    lines: Lines::Nodes,
};

/// the charts of `of`, if the registry has it, and the label matchers that
/// narrow every series to it
pub fn plans(registry: &Registry, of: &Subject) -> Result<(Vec<Plan>, String), Refusal> {
    match of {
        Subject::Fleet => Ok((FLEET.into(), String::new())),
        Subject::Machine(name) => match registry.machine(name) {
            Some(_) => Ok((MACHINE.into(), matcher("machine", &name.0))),
            None => Err(Refusal::Missing(format!("no machine {name}"))),
        },
        Subject::Service(id) => {
            let service = registry
                .service(id)
                .ok_or_else(|| Refusal::Missing(format!("no service {id}")))?;
            let plans = match service.probes.is_empty() {
                true => Vec::new(),
                false => vec![SERVICE],
            };
            let on = [
                matcher("service", &id.name.0),
                matcher("machine", &id.machine.0),
            ];
            Ok((plans, on.join(", ")))
        }
    }
}

/// the chart that shows what fired an alert of `rule`
pub fn chart_of_rule(rule: &str) -> Option<Metric> {
    match rule {
        "DiskAlmostFull" | "DiskFillingFast" => Some(Metric::Disk),
        "ServiceUnreachable" => Some(Metric::Latency),
        "MachineDown" => Some(Metric::Cpu),
        _ => None,
    }
}

impl Plan {
    /// the chart over `grid` from the answers to its series, unless they
    /// hold nothing
    pub fn chart(&self, registry: &Registry, answers: &[Vec<Range>], grid: &Grid) -> Option<Chart> {
        let unit = Unit::of(self.metric);
        let line = |name: &str, range: Option<&Range>| Line {
            name: name.to_owned(),
            values: values(range, grid, unit),
            failing: Vec::new(),
        };
        let lines: Vec<Line> = match self.lines {
            Lines::Named(names) => names
                .iter()
                .zip(answers)
                .map(|(name, ranges)| line(name, ranges.first()))
                .collect(),
            Lines::Machines => {
                let ranges = by("machine", &answers[0]);
                registry
                    .machines
                    .keys()
                    .map(|name| line(&name.0, ranges.get(name.0.as_str()).copied()))
                    .collect()
            }
            Lines::Nodes => {
                let (latency, failing) = (by("prober", &answers[0]), by("prober", &answers[1]));
                registry
                    .nodes
                    .iter()
                    .map(|node| {
                        let failed: Vec<bool> =
                            values(failing.get(node.0.as_str()).copied(), grid, unit)
                                .iter()
                                .map(Option::is_some)
                                .collect();
                        Line {
                            failing: grid.spans(&failed),
                            ..line(&node.0, latency.get(node.0.as_str()).copied())
                        }
                    })
                    .collect()
            }
        };
        lines
            .iter()
            .any(|line| !line.failing.is_empty() || line.values.iter().any(Option::is_some))
            .then_some(Chart {
                metric: self.metric,
                lines,
            })
    }
}

/// each range by its value of `label`
pub fn by<'a>(label: &str, ranges: &'a [Range]) -> BTreeMap<&'a str, &'a Range> {
    ranges
        .iter()
        .filter_map(|range| Some((range.labels.get(label)?.as_str(), range)))
        .collect()
}

/// a range's values on the grid, unset where nothing was measured
pub fn values(range: Option<&Range>, grid: &Grid, unit: Unit) -> Vec<Option<f64>> {
    let mut values = vec![None; grid.points];
    for (at, value) in range.into_iter().flat_map(|range| &range.points) {
        if let Some(index) = grid.index(*at) {
            values[index] = value.map(|value| unit.round(value));
        }
    }
    values
}
