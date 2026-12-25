//! which LogQL a log query is: this is the one place it is written, and
//! everything a browser gives is quoted or escaped here. the labels come
//! from the data plane: `machine`, `unit` and `level` on a line from the
//! journal, `machine` and `file` on one from a darwin log file

use super::{
    alerts::NoticeLine,
    loki,
    prometheus::Labels,
    promql::{escape_regex, matcher, quote},
    read::level_named,
    registry::{Registry, ServiceEntry},
};
use crate::web::{
    query::{LogQuery, Pattern, Pick, Refusal, Search},
    wire::{AlertId, Hostname, Level, Os, ServiceId, ServiceName},
};

/// phoebe web's own lines, where each platform's module sends them
const OWN_UNIT: &str = "phoebe-web.service";
const OWN_FILE: &str = "/var/log/phoebe-web.log";

/// the journal's levels of a warning or worse, and those worse than one
const WARNED: &str = "warning|err|crit|alert|emerg";
const FAILED: &str = "err|crit|alert|emerg";

/// what a line that names itself an error holds, and one that names itself
/// a warning. Loki searches for a choice of plain texts many times faster
/// than for a real expression, so these let a few other lines through, which
/// reading them sorts out
const ERRORS: &str =
    r#"ERR|FATAL|PANIC|CRIT|ALERT|EMERG|=err|"err|\[err|=fatal|"fatal|rror: |atal: |anic: "#;
const WARNINGS: &str = r#"WARN|WRN|=warn|"warn|\[warn|<warn|arning: "#;
/// the ways to begin with a level that hold no word for it: the kernel's
/// priority, klog's letter, pino's number
const BEGINNINGS: &str = r#"^(<[0-4]>|[EWF][0-9]{4} |\{"level":[456]0)"#;

/// the texts of [ERRORS] and [WARNINGS] that lines do hold, for counting a day
/// of them: Loki takes longer with each one more
const COUNTED: &str = r#"ERR|WARN|WRN|CRIT|=err|"err|\[err|=warn|"warn|\[warn|rror: |arning: "#;

/// the word a line names its level with, for counting lines by it
const WORD: &str = r#"(?P<word>\b(?:ERROR|ERRO|ERR|FATAL|PANIC|CRIT|CRITICAL|ALERT|EMERG|WARN|WARNING|WRN)\b|(?:evel|everity|lvl)"?[=:]"?(?:err|fatal|panic|crit|warn)|[\[<](?:err|fatal|crit|warn)|\b(?:[Ee]rror|[Ff]atal|[Ww]arning): )"#;

/// the lines a query wants
#[derive(Clone, Debug)]
pub struct Plan {
    /// label matchers. a line is in at most one of these
    selectors: Vec<String>,
    /// what a line has to hold, as LogQL's line filters
    filters: String,
    /// the least severe level wanted
    pub level: Option<Level>,
    pub raw: bool,
    /// whether it asks for units by name and for nothing in their lines, so
    /// that there is little to read however long the time
    pub narrow: bool,
}

/// the query checked against the registry
pub fn plan(registry: &Registry, query: &LogQuery) -> Result<Plan, Refusal> {
    for name in query.machine.names() {
        if registry.machine(&Hostname::from(name.as_str())).is_none() {
            return Err(Refusal::Missing(format!("no machine {name}")));
        }
    }
    let mut machine = query.machine.clone();
    let mut unit = query.unit.clone();
    let mut filters = String::new();
    if let Some(id) = &query.service {
        let service = registry
            .service(id)
            .ok_or_else(|| Refusal::Missing(format!("no service {id}")))?;
        if !machine.admits(&id.machine.0) {
            return Err(Refusal::Invalid(format!(
                "{id} does not run on the machine asked for"
            )));
        }
        match own_units(id, service) {
            Some(_) if !query.unit.only.is_empty() => {
                return Err(Refusal::Invalid(
                    "give a unit or a service, not both".into(),
                ));
            }
            Some(own) => {
                machine = Pick::one(&id.machine.0);
                unit.only = own;
            }
            None => {
                let hosts: Vec<String> = service
                    .probes
                    .iter()
                    .map(|probe| escape_regex(probe.host()))
                    .collect();
                filters += &format!(" |~ {}", quote(&format!("(?i)({})", hosts.join("|"))));
            }
        }
    }
    let narrow = !unit.only.is_empty() && query.q.0.is_empty();
    filters += &holding(&query.q);
    Ok(Plan {
        selectors: selectors(registry, &machine, &unit),
        filters,
        level: query.level,
        raw: query.raw,
        narrow,
    })
}

/// the units a service writes as: its own, or for one with neither a unit
/// nor a probe the ones named after it. none for a service that is only
/// known by the hosts it answers at
fn own_units(id: &ServiceId, service: &ServiceEntry) -> Option<Vec<String>> {
    match &service.unit {
        Some(unit) => Some(vec![unit.clone()]),
        None if service.probes.is_empty() => Some(vec![format!("{}.service", id.name)]),
        None => None,
    }
}

/// `label="a"`, or `label=~"a|b"` for several names, `!` before the `=` for
/// none of them
fn choice(label: &str, not: bool, names: &[&String]) -> String {
    match names {
        [name] => {
            let sign = if not { "!=" } else { "=" };
            format!("{label}{sign}{}", quote(name))
        }
        names => {
            let names: Vec<String> = names.iter().map(|name| escape_regex(name)).collect();
            let sign = if not { "!~" } else { "=~" };
            format!("{label}{sign}{}", quote(&names.join("|")))
        }
    }
}

fn selectors(registry: &Registry, machine: &Pick, unit: &Pick) -> Vec<String> {
    let mut on = vec![match machine.only.is_empty() {
        true => r#"machine=~".+""#.to_owned(),
        false => choice("machine", false, &machine.only.iter().collect::<Vec<_>>()),
    }];
    if !machine.not.is_empty() {
        on.push(choice(
            "machine",
            true,
            &machine.not.iter().collect::<Vec<_>>(),
        ));
    }
    let runs = |os: Os| {
        registry
            .machines
            .iter()
            .any(|(name, entry)| entry.os == os && machine.admits(&name.0))
    };
    let (journal, darwin) = (runs(Os::NixOs), runs(Os::Darwin));

    let is_file = |name: &&String| name.starts_with('/');
    let (files, units): (Vec<&String>, Vec<&String>) = unit.not.iter().partition(is_file);
    if !units.is_empty() {
        on.push(choice("unit", true, &units));
        if darwin && let Some(files) = files_named_after(&units) {
            on.push(format!("file!~{}", quote(&files)));
        }
    }
    if !files.is_empty() {
        on.push(choice("file", true, &files));
    }
    if unit.only.is_empty() {
        return vec![on.join(", ")];
    }

    let on = on.join(", ");
    let (files, units): (Vec<&String>, Vec<&String>) = unit.only.iter().partition(is_file);
    let mut selectors = Vec::new();
    if !units.is_empty() && journal {
        selectors.push(format!("{on}, {}", choice("unit", false, &units)));
    }
    if darwin {
        let named: Vec<String> = files
            .iter()
            .map(|file| escape_regex(file))
            .chain(files_named_after(&units))
            .collect();
        match (files.as_slice(), named.len()) {
            (_, 0) => {}
            ([file], 1) => selectors.push(format!("{on}, {}", matcher("file", file))),
            _ => selectors.push(format!("{on}, file=~{}", quote(&named.join("|")))),
        }
    }
    if selectors.is_empty() {
        // a file on a machine that keeps a journal, which holds nothing
        selectors.push(format!(
            "{on}, {}",
            choice("unit", false, &unit.only.iter().collect::<Vec<_>>())
        ));
    }
    selectors
}

/// the files launchd jobs write to, as an expression: a job writes to one of
/// its own name, when it writes to one at all. systemd's units have none. Loki
/// is ten times slower at an expression that ends in `[^/]*`
fn files_named_after(units: &[&String]) -> Option<String> {
    let stems: Vec<String> = units
        .iter()
        .filter(|unit| {
            ![".service", ".scope", ".socket", ".timer", ".mount"]
                .iter()
                .any(|kind| unit.ends_with(kind))
        })
        .map(|unit| {
            let name = unit.rsplit('.').next().unwrap_or(unit);
            format!(".*/{}.*", escape_regex(name))
        })
        .collect();
    (!stems.is_empty()).then(|| stems.join("|"))
}

/// a search as line filters
fn holding(search: &Search) -> String {
    search
        .0
        .iter()
        .map(|term| {
            let sign = if term.wanted { "|~" } else { "!~" };
            let pattern = match &term.pattern {
                Pattern::Text(text) => escape_regex(text),
                Pattern::Regex(pattern) => pattern.clone(),
            };
            format!(" {sign} {}", quote(&format!("(?i){pattern}")))
        })
        .collect()
}

impl Plan {
    /// the queries that between them hold every line the plan wants, each at
    /// most once, and lines it does not that [Plan::wants] leaves out.
    ///
    /// most programs write to the journal at info whatever a line says, so a
    /// warning is one by its label, or a line filed lower that names itself
    /// one
    pub fn lines(&self) -> Vec<String> {
        let filters = &self.filters;
        let (labels, words) = match self.level {
            Some(Level::Error) => (FAILED, ERRORS.to_owned()),
            Some(Level::Warn) => (WARNED, format!("{ERRORS}|{WARNINGS}")),
            Some(Level::Info | Level::Debug) | None => {
                return self.every_level();
            }
        };
        let written = format!(
            "|~ {} or {}",
            quote(&format!("({words})")),
            quote(BEGINNINGS)
        );
        self.selectors
            .iter()
            .flat_map(|on| {
                [
                    format!(r#"{{{on}, level=~"{labels}"}}{filters}"#),
                    format!(r#"{{{on}, level!~"{WARNED}"}} {written}{filters}"#),
                ]
            })
            .collect()
    }

    /// the same lines, those of every level with them
    pub fn every_level(&self) -> Vec<String> {
        self.selectors
            .iter()
            .map(|on| format!("{{{on}}}{}", self.filters))
            .collect()
    }

    pub fn wants(&self, level: Level) -> bool {
        self.level.is_none_or(|least| level <= least)
    }

    /// how many lines there are over each `window`, by the labels in `by`
    /// and the level the journal files them at
    pub fn count_filed(&self, by: &str, window: &str) -> Vec<String> {
        self.selectors
            .iter()
            .map(|on| {
                let filters = &self.filters;
                format!("sum by ({by}) (count_over_time({{{on}}}{filters} [{window}]))")
            })
            .collect()
    }

    /// how many of the lines filed below a warning name themselves one or
    /// worse over each `window`, by the labels in `by` and the `word` they do
    /// it with
    pub fn count_written(&self, by: &str, window: &str) -> Vec<String> {
        let (words, word) = (quote(&format!("({COUNTED})")), quote(WORD));
        self.selectors
            .iter()
            .map(|on| {
                let filters = &self.filters;
                format!(
                    r#"sum by ({by}) (count_over_time({{{on}, level!~"{WARNED}"}} |~ {words}{filters} | regexp {word} [{window}]))"#
                )
            })
            .collect()
    }
}

/// the level a count's labels stand for: the `word` its lines name it with,
/// else the one they are filed at, else the one Loki guessed
pub fn counted_level(labels: &Labels) -> Level {
    if let Some(word) = labels.get("word") {
        let word = word.trim_end_matches(|c: char| !c.is_ascii_alphabetic());
        let start = word
            .rfind(|c: char| !c.is_ascii_alphabetic())
            .map_or(0, |at| at + 1);
        return level_named(&word[start..]).unwrap_or(Level::Info);
    }
    labels
        .get("level")
        .or_else(|| labels.get("detected_level"))
        .map_or(Level::Info, |name| loki::level(name))
}

/// the registry service that writes as `unit` on `machine`
pub fn service_of(registry: &Registry, machine: &Hostname, unit: &str) -> Option<ServiceName> {
    registry
        .services
        .iter()
        .filter(|(id, _)| id.machine == *machine)
        .find(|(id, service)| {
            own_units(id, service).is_some_and(|own| {
                own.iter().any(|own| {
                    own == unit
                        || unit.rsplit_once('/').is_some_and(|(_, file)| {
                            file.starts_with(own.rsplit('.').next().unwrap_or(own))
                        })
                })
            })
        })
        .map(|(id, _)| id.name.clone())
}

/// the LogQL of phoebe's own notice lines on every node, one per platform
/// the nodes run, for one alert or all of them
pub fn notices(registry: &Registry, alert: Option<&AlertId>) -> Vec<String> {
    let filter = match alert {
        Some(id) => format!("{}{{\"alert\":\"{id}\"", NoticeLine::MARK),
        None => format!("{}{{\"alert\":", NoticeLine::MARK),
    };
    let mut platforms: Vec<Os> = registry
        .nodes
        .iter()
        .filter_map(|node| registry.machine(node).map(|entry| entry.os))
        .collect();
    platforms.sort_by_key(|os| *os == Os::Darwin);
    platforms.dedup();
    platforms
        .into_iter()
        .map(|os| {
            let selector = match os {
                Os::NixOs => matcher("unit", OWN_UNIT),
                Os::Darwin => matcher("file", OWN_FILE),
            };
            format!("{{{selector}}} |= {}", quote(&filter))
        })
        .collect()
}
