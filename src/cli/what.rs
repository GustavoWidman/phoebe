//! what a command is asked about: a machine, what one name writes on it, or
//! that name on every machine it is on

use std::{collections::BTreeSet, fmt};

use crate::web::{
    live::{
        logs::{own_units, writes_as},
        registry::Registry,
    },
    query::Refusal,
    wire::{Hostname, LogSource, ServiceId},
};

/// how many names that are close to one nobody has are told
const CLOSEST: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct What {
    /// every machine unless given
    pub machine: Option<Hostname>,
    /// everything unless given
    pub name: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    /// a registered service, on each machine asked about that runs it
    Service(Vec<ServiceId>),
    /// a unit or a log file, as lines name it
    Unit(String),
}

impl What {
    /// `MACHINE`, `NAME` or `MACHINE/NAME`. a word that is both a machine and
    /// a name is the machine, and the name of a service is the service
    pub fn read(text: Option<&str>, registry: &Registry) -> Result<Self, Refusal> {
        let (machine, name) = match text.map(|text| (text, text.split_once('/'))) {
            None => (None, None),
            // a log file is a path
            Some((text, Some(("", _)))) => (None, Some(text)),
            Some((_, Some((machine, name)))) => (Some(machine), Some(name)),
            Some((text, None)) if registry.machine(&text.into()).is_some() => (Some(text), None),
            Some((text, None)) => (None, Some(text)),
        };
        let machine = machine.map(Hostname::from);
        if let Some(machine) = machine.as_ref()
            && registry.machine(machine).is_none()
        {
            let machines: Vec<&str> = registry.machines.keys().map(|name| &*name.0).collect();
            return Err(Refusal::Missing(format!(
                "no machine {machine:?}; the machines are {}",
                machines.join(", "),
                machine = machine.0,
            )));
        }
        let name = name.filter(|name| !name.is_empty()).map(|name| {
            let of_it = |id: &&ServiceId| {
                id.name.0 == name && machine.as_ref().is_none_or(|on| *on == id.machine)
            };
            let services: Vec<ServiceId> =
                registry.services.keys().filter(of_it).cloned().collect();
            match services.is_empty() {
                true => Name::Unit(name.to_owned()),
                false => Name::Service(services),
            }
        });
        // a service that a single machine runs says which
        let machine = machine.or_else(|| match &name {
            Some(Name::Service(services)) if services.len() == 1 => {
                Some(services[0].machine.clone())
            }
            _ => None,
        });
        Ok(Self { machine, name })
    }

    /// the machines asked about, none for all of them
    pub fn machines(&self) -> impl Iterator<Item = &Hostname> {
        let services = match &self.name {
            Some(Name::Service(services)) if self.machine.is_none() => services.as_slice(),
            _ => &[],
        };
        let running = services.iter().map(|id| &id.machine);
        self.machine.iter().chain(running)
    }

    /// the units its name stands for, none without a name
    pub fn units(&self, registry: &Registry) -> Result<Vec<String>, Refusal> {
        match &self.name {
            None => Ok(Vec::new()),
            Some(Name::Unit(name)) if name.contains(['.', '/']) => Ok(vec![name.clone()]),
            // systemd's unit, and the launchd job
            Some(Name::Unit(name)) => Ok(vec![format!("{name}.service"), name.clone()]),
            Some(Name::Service(services)) => {
                let mut units: Vec<String> = services
                    .iter()
                    .filter_map(|id| own_units(id, registry.service(id)?))
                    .flatten()
                    .collect();
                units.sort();
                units.dedup();
                match units.is_empty() {
                    true => Err(Refusal::Missing(format!(
                        "{self} is known by its probes alone, so which unit writes its logs is not known; `phoebe units {}` lists those that write there",
                        services[0].machine
                    ))),
                    false => Ok(units),
                }
            }
        }
    }

    /// whether the lines of `source` are among its own
    pub fn holds(&self, source: &LogSource, units: &[String]) -> bool {
        let mut machines = self.machines().peekable();
        let on = machines.peek().is_none() || machines.any(|name| *name == source.machine);
        on && (self.name.is_none() || units.iter().any(|unit| writes_as(unit, &source.unit)))
    }

    /// why there is nothing of a unit that no line of the last 24 hours names,
    /// and what has a name close to its. none for a machine or a service, which
    /// are there whether they write or not
    pub fn unheard(&self, registry: &Registry, sources: &[LogSource]) -> Result<(), Refusal> {
        let Some(Name::Unit(name)) = &self.name else {
            return Ok(());
        };
        let units = self.units(registry)?;
        if sources.iter().any(|source| self.holds(source, &units)) {
            return Ok(());
        }
        let on = self.machine.as_ref();
        let services = registry.services.keys();
        let running = services.clone().filter(|id| id.name.0 == *name);
        let writing = sources
            .iter()
            .filter(|source| units.iter().any(|unit| writes_as(unit, &source.unit)));
        let elsewhere: BTreeSet<&str> = running
            .map(|id| id.machine.0.as_str())
            .chain(writing.map(|source| source.machine.0.as_str()))
            .collect();
        let written = sources
            .iter()
            .filter(|source| on.is_none_or(|on| *on == source.machine))
            .map(|source| source.unit.as_str());
        let named = services.map(|id| id.name.0.as_str());
        let machines = registry.machines.keys().map(|name| name.0.as_str());
        let close = closest(name, written.chain(named).chain(machines));
        Err(Refusal::Missing(format!(
            "no unit {name:?} wrote in the last 24 h{}{}",
            on.map(|on| format!(" on {on}")).unwrap_or_default(),
            match elsewhere.is_empty() {
                true if close.is_empty() => String::new(),
                true => format!("; close to it: {}", close.join(", ")),
                false => {
                    let machines: Vec<&str> = elsewhere.into_iter().collect();
                    format!("; it is on {}", machines.join(", "))
                }
            }
        )))
    }
}

/// as a reader names it
impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match &self.name {
            None => None,
            Some(Name::Unit(name)) => Some(name.as_str()),
            Some(Name::Service(services)) => Some(services[0].name.0.as_str()),
        };
        match (&self.machine, name) {
            (None, None) => f.write_str("the fleet"),
            (Some(machine), None) => write!(f, "{machine}"),
            (None, Some(name)) => f.write_str(name),
            (Some(machine), Some(name)) => write!(f, "{machine}/{name}"),
        }
    }
}

/// the few of `names` that are `wanted` but for a slip or two, or hold it
pub fn closest<'a>(wanted: &str, names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let wanted = stem(wanted);
    let mut close: Vec<(usize, &str)> = names
        .filter_map(|name| {
            let stem = stem(name);
            let slips = slips(&wanted, &stem);
            let holds = wanted.len() >= 3 && stem.contains(&wanted);
            (holds || slips <= (wanted.chars().count() / 3).min(3)).then_some((slips, name))
        })
        .collect();
    close.sort();
    close.dedup();
    close
        .into_iter()
        .take(CLOSEST)
        .map(|(_, name)| name)
        .collect()
}

/// what is told apart in a name: not its kind, nor where its file is
fn stem(name: &str) -> String {
    let name = name.rsplit('/').next().unwrap_or(name);
    let name = name.strip_suffix(".service").unwrap_or(name);
    name.strip_suffix(".log").unwrap_or(name).to_lowercase()
}

/// how many characters have to be put in, left out or changed to make one of
/// the other
fn slips(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, a) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, b) in b.iter().enumerate() {
            let changed = corner + usize::from(a != *b);
            corner = row[j + 1];
            row[j + 1] = changed.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
