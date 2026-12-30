//! which LogQL a log query is, and how the store's own lines read

use std::sync::Arc;

use regex::Regex;

use super::Recorded;
use crate::web::{
    live::{
        logs::{self, Plan},
        loki::{self, Entry, Tailed},
        prometheus::Labels,
        read::{LEVELS, Written, read},
    },
    query::{LogQuery, Pick, Refusal, Search},
    wire::*,
};

#[test]
fn a_line_of_the_stores_own_is_its_message() {
    let entries = loki::streams(&Recorded::file("loki/journal.json")).unwrap();
    let lines: Vec<LogLine> = entries.iter().filter_map(|e| e.log_line()).collect();
    assert!(!lines.is_empty());
    for line in &lines {
        assert_eq!(
            (line.machine.0.as_str(), line.unit.as_str()),
            ("lab", "loki.service")
        );
        assert!(!line.text.contains("level="), "{}", line.text);
    }
    // the journal files loki's `level=warn` at info
    assert!(lines.iter().any(|line| line.level == Level::Warn));
}

#[test]
fn a_darwin_line_is_its_file_without_its_colors() {
    let entries = loki::streams(&Recorded::file("loki/files.json")).unwrap();
    assert!(!entries.is_empty());
    for entry in &entries {
        let line = entry.log_line().unwrap();
        assert_eq!(line.unit, "/var/log/coeusd.log");
        assert!(!line.text.contains('\u{1b}'), "{:?}", line.text);
        assert!(!line.text.contains(" INFO "), "{:?}", line.text);
    }
}

#[test]
fn a_tails_message_is_its_lines_or_that_some_are_missing() {
    let Tailed::Lines(entries) = loki::tailed(&Recorded::file("loki/tail.json")).unwrap() else {
        panic!("not lines");
    };
    assert!(entries.len() > 1);
    assert!(entries.windows(2).all(|pair| pair[0].ns <= pair[1].ns));
    let behind = r#"{"streams":[],"dropped_entries":[{"labels":{},"timestamp":"1"}]}"#;
    assert_eq!(loki::tailed(behind).unwrap(), Tailed::Behind);
    let idle = r#"{"streams":null}"#;
    assert_eq!(loki::tailed(idle).unwrap(), Tailed::Lines(Vec::new()));
}

#[test]
fn an_id_is_of_the_stream_the_moment_and_the_text() {
    let entry = |machine: &str, guess: &str, line: &str| Entry {
        ns: 7,
        labels: Arc::new(Labels::from([
            ("machine".to_owned(), machine.to_owned()),
            ("detected_level".to_owned(), guess.to_owned()),
        ])),
        line: line.to_owned(),
    };
    let id = entry("lab", "info", "a").id();
    // what Loki guesses of a line is no part of it
    assert_eq!(id, entry("lab", "unknown", "a").id());
    assert_ne!(id, entry("lab", "info", "b").id());
    assert_ne!(id, entry("altar", "info", "a").id());
}

fn plan(query: &LogQuery) -> Result<Plan, Refusal> {
    logs::plan(&Recorded::load().registry, query)
}

fn lines(query: LogQuery) -> Vec<String> {
    plan(&query).unwrap().lines()
}

#[test]
fn machines_and_units_are_label_matchers() {
    let picked = |machine: &str, unit: &str| {
        lines(LogQuery {
            machine: Pick::parse(machine),
            unit: Pick::parse(unit),
            ..LogQuery::default()
        })
    };
    assert_eq!(picked("", ""), [r#"{machine=~".+"}"#]);
    assert_eq!(
        picked("lab,oracle-1", "a.service"),
        [r#"{machine=~"lab|oracle-1", unit="a.service"}"#]
    );
    assert_eq!(
        picked("!lab", "!a.service,!b.service,!/var/log/c.log"),
        [
            r#"{machine=~".+", machine!="lab", unit!~"a\\.service|b\\.service", file!="/var/log/c.log"}"#
        ]
    );
    // a unit a darwin line gives is its file; a launchd label is the file
    // named after it
    assert_eq!(
        picked("altar", "/var/log/a.log"),
        [r#"{machine="altar", file="/var/log/a.log"}"#]
    );
    assert_eq!(
        picked("altar", "org.nixos.coeusd"),
        [r#"{machine="altar", file=~".*/coeusd.*"}"#]
    );
    // names of both kinds are two queries, as no line has both labels
    assert_eq!(
        picked("", "a.service,/var/log/a.log"),
        [
            r#"{machine=~".+", unit="a.service"}"#,
            r#"{machine=~".+", file="/var/log/a.log"}"#,
        ]
    );
}

#[test]
fn a_machine_the_fleet_has_not_is_refused() {
    let nowhere = LogQuery {
        machine: Pick::parse("!nowhere"),
        ..LogQuery::default()
    };
    assert!(matches!(plan(&nowhere), Err(Refusal::Missing(_))));
}

#[test]
fn a_search_is_line_filters_with_nothing_left_to_interpret() {
    let search = |q: &str| {
        lines(LogQuery {
            machine: Pick::parse("lab"),
            q: Search::parse(q).unwrap(),
            ..LogQuery::default()
        })
    };
    assert_eq!(
        search(r#"a.b "} or {" -"c d" /x|y\d/"#),
        [r#"{machine="lab"} |~ "(?i)a\\.b" |~ "(?i)\\} or \\{" !~ "(?i)c d" |~ "(?i)x|y\\d""#]
    );
    let hostile = Pick::one(r#"x"} |= "y"#);
    assert_eq!(
        lines(LogQuery {
            machine: Pick::parse("lab"),
            unit: hostile,
            ..LogQuery::default()
        }),
        [r#"{machine="lab", unit="x\"} |= \"y"}"#]
    );
}

/// a level asks for the lines the journal files at it, and for those filed
/// lower that hold a word for it
#[test]
fn a_level_is_the_journals_or_the_lines_own() {
    let least = |level| {
        plan(&LogQuery {
            machine: Pick::parse("lab"),
            level: Some(level),
            ..LogQuery::default()
        })
        .unwrap()
    };
    let warned = least(Level::Warn);
    let queries = warned.lines();
    assert_eq!(queries.len(), 2);
    assert_eq!(
        queries[0],
        r#"{machine="lab", level=~"warning|err|crit|alert|emerg"}"#
    );
    assert!(
        queries[1].starts_with(r#"{machine="lab", level!~"warning|err|crit|alert|emerg"} |~ "#)
    );
    assert!(warned.wants(Level::Error) && warned.wants(Level::Warn) && !warned.wants(Level::Info));
    assert_eq!(least(Level::Debug).lines(), [r#"{machine="lab"}"#]);
}

#[test]
fn phoebes_notices_are_found_by_alert() {
    assert_eq!(
        logs::notices(&Recorded::load().registry, Some(&Fingerprint::from("ab"))),
        [
            r#"{unit="phoebe-web.service"} |= "notice {\"alert\":\"ab\"""#,
            r#"{file="/var/log/phoebe-web.log"} |= "notice {\"alert\":\"ab\"""#,
        ]
    );
}

/// the strings of the line filters and the parser in `query`
fn expressions(query: &str) -> Vec<Regex> {
    let stages = &query[query.find("|~ ").unwrap()..];
    let mut strings = Vec::new();
    let mut rest = stages;
    while let Some(at) = rest.find('"') {
        let mut string = serde_json::Deserializer::from_str(&rest[at..]).into_iter::<String>();
        strings.push(Regex::new(&string.next().unwrap().unwrap()).unwrap());
        rest = &rest[at + string.byte_offset()..];
    }
    strings
}

/// what Loki makes of lines filed at info: whether a search for `least` or
/// worse lets one through, and the level a count gives it
struct Asked {
    error: Vec<Regex>,
    warn: Vec<Regex>,
    count: Vec<Regex>,
}

impl Asked {
    fn new() -> Self {
        let least = |level| {
            plan(&LogQuery {
                level: Some(level),
                ..LogQuery::default()
            })
            .unwrap()
        };
        Self {
            error: expressions(&least(Level::Error).lines()[1]),
            warn: expressions(&least(Level::Warn).lines()[1]),
            count: expressions(&least(Level::Warn).count_written("word", "1s")[0]),
        }
    }

    fn finds(&self, least: Level, line: &str) -> bool {
        let filters = match least {
            Level::Error => &self.error,
            _ => &self.warn,
        };
        filters
            .chunks(2)
            .all(|either| either.iter().any(|one| one.is_match(line)))
    }

    fn counts(&self, line: &str) -> Level {
        let [texts, named] = self.count.as_slice() else {
            panic!("a count has one filter and one parser");
        };
        let found = texts.is_match(line).then(|| named.captures(line)).flatten();
        let labels = ["word", "value"].into_iter().map(|group| {
            let named = found.as_ref().and_then(|found| found.name(group));
            let named = named.map_or("", |named| named.as_str());
            (group.to_owned(), named.to_owned())
        });
        logs::counted_level(&labels.collect())
    }
}

fn reads(line: &str) -> Level {
    let written = Written {
        line,
        at: Ms(1_798_221_738_000),
        machine: "lab",
        filed: Some(Level::Info),
    };
    read(written).unwrap().level
}

/// where a line can name its level, `LEVEL` standing for the name
const PLACES: [&str; 46] = [
    "LEVEL it broke",
    "LEVEL: it broke",
    "LEVEL:\tit broke",
    "LEVEL:",
    "[LEVEL] it broke",
    "[LEVEL ] it broke",
    "[LEVEL]: it broke",
    "<LEVEL> it broke",
    "  LEVEL: it broke",
    "15:02:18 LEVEL it broke",
    "15:02:18.450 LEVEL: it broke",
    "2026-12-25T18:02:18Z LEVEL it broke",
    "2026-12-25T18:02:18.123456Z  LEVEL app::web: it broke",
    "2026-12-25T15:02:18-03:00 LEVEL: it broke",
    "2026-12-25 15:02:18,123 LEVEL it broke",
    "2026-12-25 18:02:18.413 UTC [77] LEVEL:  it broke",
    "2026/12/25 15:02:18 [LEVEL] 12#12: *1 it broke",
    "12/25 15:02:18 LEVEL it broke",
    "Dec 25 15:02:18 LEVEL it broke",
    "Fri Dec 25 15:02:18 2026 LEVEL: it broke",
    "Dec 25 15:02:18 lab web[7]: LEVEL: it broke",
    "Dec 25 15:02:18 lab kernel[0] (disk): LEVEL: it broke",
    "[2026-12-25 15:02:18] LEVEL: it broke",
    "[2026-12-25T18:02:18Z LEVEL app::web] it broke",
    "[2026-12-25T18:02:18Z LEVEL] it broke",
    "[2026-12-25 15:02:18] [--------] [LEVEL ] [a.go:7] it broke",
    "[2026-12-25 15:02:18] [0a1b2c3d] [LEVEL] it broke",
    "2026-12-25 15:02:18.610|LEVEL   |Web           |7  |it broke",
    "[77] LEVEL:  it broke",
    "web-1  | LEVEL it broke",
    "web-1  | 2026-12-25T18:02:18Z [LEVEL] it broke",
    "\u{1b}[31mLEVEL\u{1b}[0m it broke",
    "\u{1b}[2m2026-12-25T18:02:18Z\u{1b}[0m \u{1b}[31mLEVEL\u{1b}[0m it broke",
    "web-1  | [12/25 15:02:18] [\u{1b}[31mLEVEL\u{1b}[39m] it broke",
    r#"{"level":"LEVEL","msg":"it broke"}"#,
    r#"{"time":"2026-12-25T18:02:18Z","level": "LEVEL", "msg": "it broke"}"#,
    r#"{"msg":"it broke","severity":"LEVEL"}"#,
    r#"{"levelname":"LEVEL","message":"it broke"}"#,
    r#"{"log":{"level":"LEVEL"},"message":"it broke"}"#,
    r#"level=LEVEL msg="it broke""#,
    r#"time=2026-12-25T15:02:18-03:00 level=LEVEL msg="it broke""#,
    r#"2026-12-25T18:02:18Z msg="it \"broke\" there" lvl="LEVEL""#,
    r#"web-1  | loglevel=LEVEL msg=broke"#,
    r#"INFO level=LEVEL msg="it broke""#,
    r#"2026-12-25T18:02:18Z [info] level=LEVEL msg="it broke""#,
    r#"ts=1798221738 caller=a.go:7 severity=LEVEL err="it broke""#,
];

/// a search and a count hold their own idea of where a line names its level,
/// which has to be the one its page shows
#[test]
fn a_level_is_found_and_counted_wherever_a_line_is_read_to_name_it() {
    let asked = Asked::new();
    for place in PLACES {
        for (name, level) in LEVELS {
            let titled = name[..1].to_uppercase() + &name[1..];
            let mut shown = 0;
            for name in [name.to_owned(), name.to_uppercase(), titled] {
                let line = place.replace("LEVEL", &name);
                let level = reads(&line);
                shown += usize::from(level <= Level::Warn);
                assert_eq!(
                    asked.counts(&line).min(Level::Info),
                    level.min(Level::Info),
                    "{line}"
                );
                for least in [Level::Error, Level::Warn] {
                    assert!(level > least || asked.finds(least, &line), "{line}");
                }
            }
            assert_eq!(shown > 0, level <= Level::Warn, "{name} in {place}");
        }
    }
}

#[test]
fn a_level_without_a_word_is_found() {
    let asked = Asked::new();
    for line in [
        "<3>it broke",
        "web-1  | <2>it broke",
        "E1225 15:02:18.123456    4121 proxier.go:12] it broke",
        r#"{"level":50,"time":1798221738123,"msg":"it broke"}"#,
        r#"{"time":1798221738123,"pid":7,"level": 60,"msg":"it broke"}"#,
        "level=50 msg=broke",
    ] {
        assert_eq!(reads(line), Level::Error, "{line}");
        assert!(asked.finds(Level::Error, line), "{line}");
        assert!(asked.finds(Level::Warn, line), "{line}");
    }
}

#[test]
fn a_level_a_line_only_mentions_is_not_its_own() {
    let asked = Asked::new();
    for line in [
        "2026-12-25T18:02:18Z INFO sync finished, last error: none",
        "2026-12-25T18:02:18Z INFO build ok, last warning: none",
        "someone searched for ERROR in the docs",
        "error reading the header",
        "0 errors, 2 warnings",
        "WARNINGS are off",
        "INFO: ERROR budget at 99%",
        "[info] [error] pages built",
        "<6>ERROR budget at 99%",
        "INFO retry policy level=error,level=warn",
        "retry policy level=error",
        r#"level=info msg="rule loaded" rule="ERROR budget""#,
        r#"level=info msg="set level=error for web""#,
        r#"{"level":"info","msg":"ERROR: is what it prints"}"#,
        r#"{"level":"info","msg":"sent {\"level\":\"error\"}"}"#,
        "+ echo ERROR: no",
        "GET /error/500 200 1ms",
        "panic at the disco",
    ] {
        assert_eq!(reads(line).min(Level::Info), Level::Info, "{line}");
        assert_eq!(asked.counts(line), Level::Info, "{line}");
    }
}

#[test]
fn a_count_is_of_the_level_its_word_stands_for() {
    let counted = |label: &str, value: &str| {
        logs::counted_level(&Labels::from([(label.to_owned(), value.to_owned())]))
    };
    for word in ["ERROR ", "error: ", "[err]", "<\u{1b}[31mFATAL\u{1b}[0m>"] {
        assert_eq!(counted("word", word), Level::Error, "{word}");
    }
    for word in ["WRN\t", "Warning: ", "[warn ]", "|WARN |"] {
        assert_eq!(counted("word", word), Level::Warn, "{word}");
    }
    assert_eq!(counted("value", "critical"), Level::Error);
    assert_eq!(counted("value", "40"), Level::Warn);
    assert_eq!(counted("level", "crit"), Level::Error);
    assert_eq!(counted("detected_level", "unknown"), Level::Info);
}

#[test]
fn a_launchd_job_writes_to_the_file_named_after_it() {
    for (name, unit, writes) in [
        ("sshd.service", "sshd.service", true),
        ("sshd.service", "sshd-session.service", false),
        ("com.example.coeusd", "/var/log/coeusd.log", true),
        ("coeusd", "/var/log/coeusd.err.log", true),
        ("coeusd", "/var/log/coeusd/today.log", false),
        ("/var/log/coeusd.log", "/var/log/coeusd.log", true),
        ("/var/log/coeusd.log", "/var/log/logind.log", false),
        ("backup.service", "/var/log/services.log", false),
    ] {
        assert_eq!(logs::writes_as(name, unit), writes, "{name} as {unit}");
    }
}
