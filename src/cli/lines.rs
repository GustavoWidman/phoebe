//! the lines a question is about: which, how they are read from the store,
//! and the records they make

use std::{collections::HashMap, str::FromStr};

use clap::{Args, ValueEnum};

use super::{suggest::Suggested, what::What};
use crate::web::{
    live::registry::Registry,
    query::{LogQuery, Refusal, Search},
    source::Source,
    wire::{Hostname, Level, LogLine},
};

/// a unit writes the lines of one record at once; one that comes later starts
/// its own
const TOGETHER: i64 = 2_000;

/// which of the lines something wrote are wanted
#[derive(Args, Clone, Debug)]
pub struct Filters {
    /// Only lines that hold all of these, in any case: words, "a phrase",
    /// /a regex/. A - before one leaves out the lines that hold it
    #[arg(short, long, value_name = "SEARCH", allow_hyphen_values = true)]
    grep: Option<Grep>,

    /// The least severe level wanted
    #[arg(short, long)]
    level: Option<Level>,
}

/// a search as it was written, and as it was read
#[derive(Clone, Debug)]
struct Grep {
    written: String,
    search: Search,
}

impl FromStr for Grep {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Ok(Self {
            written: text.to_owned(),
            search: Search::parse(text)?,
        })
    }
}

impl Filters {
    /// the lines of `what` that these let through
    pub fn query(&self, what: &What, registry: &Registry) -> Result<LogQuery, Refusal> {
        let mut query = LogQuery {
            level: self.level,
            ..LogQuery::default()
        };
        query.machine.only = what.machines().map(|name| name.0.clone()).collect();
        query.unit.only = what.units(registry)?;
        if let Some(grep) = &self.grep {
            query.q = grep.search.clone();
        }
        Ok(query)
    }

    /// `command` asking for the same lines
    pub fn on(&self, command: Suggested) -> Suggested {
        let level = self.level.and_then(|level| level.to_possible_value());
        command
            .flag("--grep", self.grep.as_ref().map(|grep| &*grep.written))
            .flag("--level", level.as_ref().map(|level| level.get_name()))
    }
}

/// a line with those that carry it on, which its unit wrote right after
#[derive(Clone, Debug, PartialEq)]
pub struct Record<'a> {
    pub line: &'a LogLine,
    pub more: Vec<&'a LogLine>,
}

/// `lines`, the oldest first, as records in the order they begin. a line that
/// carries on one that is not among them begins a record itself
pub fn records(lines: &[LogLine]) -> Vec<Record<'_>> {
    let mut records: Vec<Record> = Vec::new();
    let mut last: HashMap<(&Hostname, &str), usize> = HashMap::new();
    for line in lines {
        let unit = (&line.machine, line.unit.as_str());
        let begun = last.get(&unit).map(|at| &mut records[*at]);
        match begun.filter(|record| line.more && line.at.0 - record.line.at.0 <= TOGETHER) {
            Some(record) => record.more.push(line),
            None => {
                last.insert(unit, records.len());
                records.push(Record {
                    line,
                    more: Vec::new(),
                });
            }
        }
    }
    records
}

/// the unit that wrote every one of `lines`, when it was asked for by name on
/// one machine
pub fn one_unit(what: &What, lines: &[LogLine]) -> Option<String> {
    let first = lines.first()?;
    let named = what.name.is_some() && what.machine.is_some();
    (named && lines.iter().all(|line| line.unit == first.unit)).then(|| first.unit.clone())
}

/// how many lines something wrote in the last 24 hours, for when none of those
/// asked for are there. refused when it is a unit nobody has, and none when the
/// store does not say
pub async fn wrote(source: &Source, what: &What, query: &LogQuery) -> Result<Option<u64>, Refusal> {
    let Ok(sources) = source.log_sources().await else {
        return Ok(None);
    };
    what.unheard(source.registry(), &sources)?;
    let own = sources
        .iter()
        .filter(|source| what.holds(source, &query.unit.only));
    Ok(Some(own.map(|source| source.lines).sum()))
}

/// where a line is from, without what the reader knows already: the machine
/// asked about, and the unit when every line is from one
pub fn source_of(line: &LogLine, machine: Option<&Hostname>, unit: Option<&str>) -> String {
    match machine {
        Some(_) if unit == Some(&line.unit) => String::new(),
        Some(_) => line.unit.clone(),
        None => format!("{}/{}", line.machine, line.unit),
    }
}

pub fn letter(level: Level) -> char {
    match level {
        Level::Error => 'E',
        Level::Warn => 'W',
        Level::Info => 'I',
        Level::Debug => 'D',
    }
}
