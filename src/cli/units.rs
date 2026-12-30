//! `phoebe units`: which units write, how much, and how much of it is errors

use clap::Args;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::{Common, count, table, what::What, when::Clock};
use crate::web::{
    query::Refusal,
    source::Source,
    wire::{Hostname, LogSource, Ms},
};

#[derive(Args, Clone, Debug)]
pub struct Ask {
    /// MACHINE, NAME or MACHINE/NAME, where NAME is a service, a unit or a
    /// log file; the whole fleet unless given
    pub what: Option<String>,

    /// How many units to list
    #[arg(short, value_name = "UNITS", default_value_t = 40)]
    pub n: usize,

    #[command(flatten)]
    pub common: Common,
}

#[derive(Clone, Debug, Serialize)]
pub struct Answer {
    /// the end of the 24 hours counted
    at: Ms,
    /// the node it was read from
    node: Hostname,
    what: String,
    /// the one asked about, which the text does not repeat
    machine: Option<Hostname>,
    /// the most errors first, then the most lines
    units: Vec<LogSource>,
    /// how many more there are
    left_out: usize,
}

pub async fn ask(source: &Source, ask: &Ask) -> Result<Answer, Refusal> {
    let registry = source.registry();
    let what = What::read(ask.what.as_deref(), registry)?;
    let named = what.units(registry)?;
    let at = source.now();
    let sources = source.log_sources().await?;
    what.unheard(registry, &sources)?;
    let mut units: Vec<LogSource> = sources
        .iter()
        .filter(|source| what.holds(source, &named))
        .cloned()
        .collect();
    units.sort_by_key(|unit| std::cmp::Reverse((unit.errors, unit.lines)));
    let left_out = units.len().saturating_sub(ask.n);
    units.truncate(ask.n);
    Ok(Answer {
        at,
        node: source.node().clone(),
        what: what.to_string(),
        machine: what.machine,
        units,
        left_out,
    })
}

impl super::Answer for Answer {
    fn text(&self, zone: &TimeZone) -> String {
        let units = self.units.len() + self.left_out;
        let mut text = format!(
            "{}: {} wrote in the 24 h before {}, seen from {}\n",
            self.what,
            count(units, "unit"),
            Clock::new(zone, self.at).head(),
            self.node,
        );
        if self.units.is_empty() {
            return text;
        }
        let mut rows = vec![
            ["errors", "lines", "unit", "service"]
                .map(str::to_owned)
                .into(),
        ];
        rows.extend(self.units.iter().map(|unit| {
            vec![
                unit.errors.to_string(),
                unit.lines.to_string(),
                match &self.machine {
                    Some(_) => unit.unit.clone(),
                    None => format!("{}/{}", unit.machine, unit.unit),
                },
                unit.service
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
            ]
        }));
        text.push_str(&table(&rows, &[0, 1]));
        if self.left_out > 0 {
            let left_out = self.left_out;
            text.push_str(&format!("{left_out} more; -n {units} lists them all\n"));
        }
        text
    }
}
