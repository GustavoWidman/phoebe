//! which LogQL a log query is, and how the store's own lines read

use std::sync::Arc;

use super::Recorded;
use crate::web::{
    live::{
        logs::{self, Plan},
        loki::{self, Entry, Tailed},
        prometheus::Labels,
    },
    query::{LogQuery, Pick, Refusal, Search},
    wire::*,
};

#[test]
fn a_line_of_the_stores_own_is_its_message() {
    let entries = loki::streams(&Recorded::file("loki/journal.json")).unwrap();
    let lines: Vec<LogLine> = entries.iter().filter_map(|e| e.log_line(false)).collect();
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
        let (line, raw) = (
            entry.log_line(false).unwrap(),
            entry.log_line(true).unwrap(),
        );
        assert_eq!(line.unit, "/var/log/coeusd.log");
        assert!(!line.text.contains('\u{1b}'), "{:?}", line.text);
        assert!(!line.text.contains(" INFO "), "{:?}", line.text);
        assert!(!raw.text.contains('\u{1b}') && raw.text.ends_with(&line.text));
        assert_eq!(raw.id, line.id);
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

fn on_service(path: &str) -> LogQuery {
    LogQuery {
        service: ServiceId::parse(path),
        ..LogQuery::default()
    }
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
fn a_service_is_its_unit_or_the_hosts_it_answers_at() {
    assert_eq!(
        lines(on_service("oracle-1/heimdall")),
        [r#"{machine="oracle-1", unit="heimdall.service"}"#]
    );
    assert_eq!(
        lines(on_service("oracle-2/tailscale-proxy")),
        [r#"{machine=~".+"} |~ "(?i)(tailscale\\.r3dlust\\.com)""#]
    );
    let elsewhere = LogQuery {
        machine: Pick::parse("lab"),
        ..on_service("oracle-1/heimdall")
    };
    assert!(matches!(plan(&elsewhere), Err(Refusal::Invalid(_))));
    let both = LogQuery {
        unit: Pick::parse("a.service"),
        ..on_service("oracle-1/heimdall")
    };
    assert!(matches!(plan(&both), Err(Refusal::Invalid(_))));
    // heimdall runs on oracle-1 alone
    assert!(matches!(
        plan(&on_service("oracle-2/heimdall")),
        Err(Refusal::Missing(_))
    ));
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
        logs::notices(&Recorded::load().registry, Some(&AlertId::from("ab"))),
        [
            r#"{unit="phoebe-web.service"} |= "notice {\"alert\":\"ab\"""#,
            r#"{file="/var/log/phoebe-web.log"} |= "notice {\"alert\":\"ab\"""#,
        ]
    );
}

#[test]
fn a_count_is_of_the_level_its_word_stands_for() {
    let counted = |label: &str, value: &str| {
        logs::counted_level(&Labels::from([(label.to_owned(), value.to_owned())]))
    };
    for word in ["ERROR", "error: ", "[err", r#"evel":"err"#, "evel=fatal"] {
        assert_eq!(counted("word", word), Level::Error, "{word}");
    }
    for word in ["WRN", "Warning: ", "[warn", "evel=warn"] {
        assert_eq!(counted("word", word), Level::Warn, "{word}");
    }
    assert_eq!(counted("word", ""), Level::Info);
    assert_eq!(counted("level", "crit"), Level::Error);
    assert_eq!(counted("detected_level", "unknown"), Level::Info);
}
