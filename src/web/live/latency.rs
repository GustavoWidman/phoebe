//! how long each node's probes of one service took over a stretch of time

use super::{
    prometheus::Range,
    promql::{Named, matcher},
    registry::{Registry, ServiceEntry},
    trends::values,
};
use crate::web::{
    grid::{Grid, Unit},
    wire::{Latency, Ms, NodeLatency, ServiceId},
};

/// the series it is made of: how long the probes took, and where they fail
pub const SERIES: [Named; 2] = [Named::Latency, Named::Failing];

/// the label matchers that narrow every series to one service
pub fn matchers(id: &ServiceId) -> String {
    let service = matcher("service", &id.name.0);
    format!("{service}, {}", matcher("machine", &id.machine.0))
}

/// the answers to [SERIES] on `grid`, a line for each node that probes
pub fn build(
    registry: &Registry,
    service: &ServiceEntry,
    [latency, failing]: [Vec<Range>; 2],
    grid: &Grid,
) -> Latency {
    let from = |node: &str, ranges: &[Range], unit| {
        let mut ranges = ranges.iter();
        let range = ranges.find(|range| range.labels.get("prober").is_some_and(|by| by == node));
        values(range, grid, unit)
    };
    let nodes = match service.probes.is_empty() {
        true => [].iter(),
        false => registry.nodes.iter(),
    };
    Latency {
        from: Ms(grid.from),
        step_ms: grid.step,
        points: grid.points as u32,
        nodes: nodes
            .map(|node| {
                let failed = from(&node.0, &failing, Unit::Fraction);
                let failed: Vec<bool> = failed.iter().map(Option::is_some).collect();
                NodeLatency {
                    node: node.clone(),
                    values: from(&node.0, &latency, Unit::Millis),
                    failing: grid.spans(&failed),
                }
            })
            .collect(),
    }
}
