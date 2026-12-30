//! which LogQL a log query is: this is the one place it is written, and
//! everything a browser gives is quoted or escaped here. the labels come
//! from the data plane: `machine`, `unit` and `level` on a line from the
//! journal, `machine` and `file` on one from a darwin log file

use super::{
    alerts::NoticeLine,
    loki,
    prometheus::Labels,
    promql::{escape_regex, matcher, quote},
    read::{LEVELS, plain, structured_level},
    registry::{Registry, ServiceEntry},
};
use crate::web::{
    query::{LogQuery, Pattern, Pick, Refusal, Search},
    wire::{Fingerprint, Hostname, Level, Os, ServiceId, ServiceName},
};

/// phoebe web's own lines, where each platform's module sends them
const OWN_UNIT: &str = "phoebe-web.service";
const OWN_FILE: &str = "/var/log/phoebe-web.log";

/// the journal's levels of a warning or worse, and those worse than one
const WARNED: &str = "warning|err|crit|alert|emerg";
const FAILED: &str = "err|crit|alert|emerg";

/// a text of every name of an error, whatever its case, and one of every name
/// of a warning. Loki searches for a choice of plain texts many times faster
/// than for a real expression, and takes longer with each one more, so these
/// are few, and [names_itself] looks at the lines they let through
const ERRORS: &str = "ER|FATAL|PANIC|CRIT|rr|ror|atal|anic|rit|lert|merg";
const WARNINGS: &str = "WARN|WRN|arn|wrn|Wrn";
/// pino's numbers for a warning or worse
const NUMBERS: &str = r#"":40|":50|":60|": 40|": 50|": 60|l=40|l=50|l=60"#;
/// the kernel's priority and klog's letter
const SIGNS: &str = r"^\s*(?:[\w.-]+-\d+ +\|\s*)?(?:<[0-4]>|[EWF]\d{4} )";

/// an expression for the lines that [read](super::read::read) finds to name a
/// level of `least` or worse with a word or a number, where they name it: past
/// the time and what loggers put beside it, or by a key of a JSON or logfmt
/// line. the name is in the group `word` or `value`.
///
/// Loki takes ten times as long for an expression Go compiles to more than 500
/// instructions. this one is under 485
fn names_itself(least: Level) -> String {
    let names = LEVELS.iter().filter(|(_, level)| *level <= least);
    let names = names.map(|(name, _)| *name).collect::<Vec<_>>().join("|");
    let name = format!("(?i:{names})");
    let loud = names.to_uppercase();
    // blanks and a terminal's colors
    let gap = r"(?:\s|\x1b\[[\d;]*m)*";
    let time = r"(?:[A-Z][a-z][a-z],? )*[\d /T-]*:\d+:[\d.,]+ ?[\d:+UTCGMZ-]*";
    let container = format!(r"[\w.-]+-\d+ +\|{gap}");
    let sender = r"\S+ [^\[:]+\[\d+\][^:]*: +";
    let ids = r"(?:\[[-\da-f]+\] *)*";
    let head =
        format!(r"{gap}(?:{container})?(?:\[?{time}(?:[\s|\]]|\x1b\[[\d;]*m)*(?:{sender})?)?{ids}");
    let word =
        format!(r"[\[<|]{gap}{name}{gap}[\]>|]|(?:{loud})(?:[\s|\]:\x1b]|$)|{name}:(?:\s|$)");
    let lower = r"(?:[\[<]?(?i:info?|notice|debug)[\]>]?:? +)?";
    let pairs = r#"(?:[\w.@-]+=(?:"(?:[^"\\]|\\.)*"|(?:[^"\s]\S*)?)\s+)*"#;
    let key = r#"(?:(?:log\.?)?level(?:name)?|lvl|severity)"?\s*[:=]"#;
    let ended = r#"(?:[\s"}\x1b,]|$)"#;
    format!(
        r#"(?s)^{head}(?:(?P<word>{word})|(?:\{{.*?"|{lower}{pairs}){key}{gap}"?(?P<value>{name}|[456]0){ended})"#
    )
}

/// the lines a query wants
#[derive(Clone, Debug)]
pub struct Plan {
    /// label matchers. a line is in at most one of these
    selectors: Vec<String>,
    filters: String,
    /// the least severe level wanted
    pub level: Option<Level>,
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
    Ok(Plan {
        selectors: selectors(registry, &query.machine, &query.unit),
        filters: holding(&query.q),
        level: query.level,
        narrow: !query.unit.only.is_empty() && query.q.0.is_empty(),
    })
}

/// a question Loki refuses when it cannot read `pattern`, and answers at once
/// when it can. asked for lines, it finds none rather than refuse
pub fn read_expression(pattern: &str) -> String {
    let pattern = quote(pattern);
    format!(r#"label_replace(vector(0), "a", "", "b", {pattern})"#)
}

/// the units a service writes as: its own, or for one with neither a unit
/// nor a probe the ones named after it. none for a service that is only
/// known by the hosts it answers at
pub fn own_units(id: &ServiceId, service: &ServiceEntry) -> Option<Vec<String>> {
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
        .filter_map(|unit| Some(format!(".*/{}.*", escape_regex(job(unit)?))))
        .collect();
    (!stems.is_empty()).then(|| stems.join("|"))
}

/// what a launchd job names its log file: the last part of its label. none
/// for a unit of systemd's, or for a log file itself
fn job(unit: &str) -> Option<&str> {
    let systemd = [".service", ".scope", ".socket", ".timer", ".mount"];
    let job = !unit.starts_with('/') && !systemd.iter().any(|kind| unit.ends_with(kind));
    job.then(|| unit.rsplit('.').next().unwrap_or(unit))
}

/// whether `name`, a unit, a launchd label or a log file, is the one that
/// writes as `unit`
pub fn writes_as(name: &str, unit: &str) -> bool {
    name == unit
        || unit
            .strip_prefix('/')
            .and_then(|path| path.rsplit('/').next())
            .zip(job(name))
            .is_some_and(|(file, job)| file.starts_with(job))
}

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
        let (least, labels, texts) = match self.level {
            Some(Level::Error) => (Level::Error, FAILED, ERRORS.to_owned()),
            Some(Level::Warn) => (Level::Warn, WARNED, format!("{ERRORS}|{WARNINGS}")),
            Some(Level::Info | Level::Debug) | None => {
                return self.every_level();
            }
        };
        let signs = quote(SIGNS);
        let written = format!(
            "|~ {} or {signs} |~ {} or {signs}",
            quote(&format!("{texts}|{NUMBERS}")),
            quote(&names_itself(least)),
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
    /// worse over each `window`, by the labels in `by`, the `word` among them,
    /// and the `value`: whichever of the two they do it with. a line that has
    /// no word for its level, only a number, a priority or a letter, may be
    /// left out
    pub fn count_written(&self, by: &str, window: &str) -> Vec<String> {
        let texts = quote(&format!("{ERRORS}|{WARNINGS}"));
        let named = quote(&names_itself(Level::Warn));
        self.selectors
            .iter()
            .map(|on| {
                let filters = &self.filters;
                format!(
                    r#"sum by ({by}, value) (count_over_time({{{on}, level!~"{WARNED}"}} |~ {texts}{filters} | regexp {named} [{window}]))"#
                )
            })
            .collect()
    }
}

/// the level a count's labels stand for: the one its lines name in a `word`
/// or a `value`, else the one they are filed at, else the one Loki guessed
pub fn counted_level(labels: &Labels) -> Level {
    // Loki gives the one of them that a line has not as an empty label
    let named = ["word", "value"].map(|label| labels.get(label));
    if let Some(named) = named.into_iter().flatten().find(|name| !name.is_empty()) {
        return plain(named)
            .split(|c: char| !c.is_ascii_alphanumeric())
            .find_map(structured_level)
            .unwrap_or(Level::Info);
    }
    labels
        .get("level")
        .or_else(|| labels.get("detected_level"))
        .map_or(Level::Info, |name| loki::level(name))
}

pub fn service_of(registry: &Registry, machine: &Hostname, unit: &str) -> Option<ServiceName> {
    registry
        .services
        .iter()
        .filter(|(id, _)| id.machine == *machine)
        .find(|(id, service)| {
            own_units(id, service).is_some_and(|own| own.iter().any(|own| writes_as(own, unit)))
        })
        .map(|(id, _)| id.name.clone())
}

/// the LogQL of phoebe's own notice lines on every node, one per platform
/// the nodes run, for one alert or all of them
pub fn notices(registry: &Registry, alert: Option<&Fingerprint>) -> Vec<String> {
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
