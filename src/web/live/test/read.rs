//! how a stored line reads: its level, its message and its fields

use crate::web::{
    live::read::{Reading, Written, read},
    wire::{Level, Ms},
};

/// 2026-12-25 15:02:18 in Brazil, 18:02:18 UTC
const AT: i64 = 1_798_221_738_000;

fn filed(level: Option<Level>, line: &str) -> Option<Reading> {
    read(Written {
        line,
        at: Ms(AT),
        machine: "lab",
        filed: level,
    })
}

/// a line the journal filed at info
fn info(line: &str) -> Reading {
    filed(Some(Level::Info), line).unwrap_or_else(|| panic!("{line:?} is left out"))
}

fn fields(reading: &Reading) -> Vec<(&str, &str)> {
    reading
        .fields
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect()
}

/// each line is its level and its message, with nothing beside them
#[track_caller]
fn reads(line: &str, level: Level, text: &str) {
    let reading = info(line);
    assert_eq!(
        (reading.level, reading.text.as_str()),
        (level, text),
        "{line}"
    );
    assert_eq!(fields(&reading), [], "{line}");
    assert!(!reading.more, "{line}");
}

#[test]
fn a_time_that_repeats_the_rows_is_dropped() {
    for time in [
        "2026-12-25T18:02:18.123Z",
        "2026-12-25T15:02:18-03:00",
        "2026-12-25 15:02:18-03",
        "2026/12/25 15:02:18",
        "2026/12/25 15:02:18.250000",
        "2026-12-25 18:02:18.413029",
        "2026-12-25 18:02:18.413 UTC",
        "[2026-12-25 15:02:18]",
        "[12/25 15:02:18]",
        "Dec 25 15:02:18.120",
        "Fri Dec 25 15:02:18.340",
        "Fri Dec 25 15:02:18 2026",
        "15:02:18.450",
        // a second or two passes before a line is stored
        "15:02:16",
    ] {
        reads(
            &format!("{time} the job is done"),
            Level::Info,
            "the job is done",
        );
        reads(
            &format!("{time} WARN  the job is late"),
            Level::Warn,
            "the job is late",
        );
    }
}

#[test]
fn a_time_that_is_not_the_rows_is_kept() {
    // shipped two hours and seven minutes late
    let late = info("2026-12-25 12:55:18.413029 INFO the job is done");
    assert_eq!(late.text, "the job is done");
    assert_eq!(fields(&late), [("time", "2026-12-25 12:55:18.413029")]);
    // two days before, at this hour
    let before = info("2026-12-23 15:02:18 the job is done");
    assert_eq!(fields(&before), [("time", "2026-12-23 15:02:18")]);
    for line in [
        "backup of 2026-12-25 15:02:18 done",
        "the disk check completed at Fri Dec 25 15:02:18 2026",
        "2026-12-25 is a holiday",
        "15:02:18",
        "12.5 GiB copied",
    ] {
        reads(line, Level::Info, line);
    }
}

#[test]
fn the_level_a_line_names_stands_in_for_info() {
    for (line, level, text) in [
        ("INF listening", Level::Info, "listening"),
        ("WRN retrying", Level::Warn, "retrying"),
        ("ERRO it broke", Level::Error, "it broke"),
        ("[warn] retrying", Level::Warn, "retrying"),
        ("<warn> retrying", Level::Warn, "retrying"),
        ("<3>it broke", Level::Error, "it broke"),
        ("DEBUG: poll", Level::Debug, "poll"),
        ("error: it broke", Level::Error, "it broke"),
        ("Error: it broke", Level::Error, "it broke"),
        ("warning: warning: it creaks", Level::Warn, "it creaks"),
        (
            "panic: assignment to entry in nil map",
            Level::Error,
            "panic: assignment to entry in nil map",
        ),
        ("error: panic: it broke", Level::Error, "panic: it broke"),
        (
            "ERROR [\u{3000}err] it broke",
            Level::Error,
            "[\u{3000}err] it broke",
        ),
        (
            "LOG:  checkpoint starting",
            Level::Info,
            "checkpoint starting",
        ),
        (
            "FATAL:  role \"web\" does not exist",
            Level::Error,
            "role \"web\" does not exist",
        ),
    ] {
        reads(line, level, text);
    }
}

#[test]
fn a_word_of_the_message_is_not_a_level() {
    for line in [
        "the last error was a while ago",
        "0 errors, 2 warnings",
        "error=null",
        "error reading the header",
        "GET /error/500 200 1ms",
        "Error handling is on",
        "INFORMATION_SCHEMA is ready",
        "[error-pages] built",
    ] {
        reads(line, Level::Info, line);
    }
}

#[test]
fn a_warning_of_the_journals_stands() {
    let warned = filed(Some(Level::Warn), "warning: hostname does not resolve").unwrap();
    assert_eq!(
        (warned.level, warned.text.as_str()),
        (Level::Warn, "hostname does not resolve")
    );
    assert_eq!(fields(&warned), []);
    // the word it goes against is not lost
    let failed = filed(Some(Level::Error), "INFO going down").unwrap();
    assert_eq!(
        (failed.level, failed.text.as_str()),
        (Level::Error, "going down")
    );
    assert_eq!(fields(&failed), [("level", "INFO")]);
    // a file has no level of its own
    assert_eq!(filed(None, "ready").unwrap().level, Level::Info);
    assert_eq!(filed(None, "ERROR no").unwrap().level, Level::Error);
}

#[test]
fn a_json_line_is_its_message_and_its_fields_in_order() {
    let reading = info(
        r#"{"timestamp":"2026-12-25T15:02:18.9-03:00","level":"ERROR","message":"cannot load","zone":"b","http":{"status":502,"path":"/a"},"tags":["x",1],"cause":null,"note":"","again":false}"#,
    );
    assert_eq!(
        (reading.level, reading.text.as_str()),
        (Level::Error, "cannot load")
    );
    assert_eq!(
        fields(&reading),
        [
            ("zone", "b"),
            ("http.status", "502"),
            ("http.path", "/a"),
            ("tags", r#"["x",1]"#),
            ("again", "false"),
        ]
    );
    let nested =
        info(r#"{"level":"INFO","fields":{"message":"started","port":"80"},"target":"web"}"#);
    assert_eq!(nested.text, "started");
    assert_eq!(fields(&nested), [("fields.port", "80"), ("target", "web")]);
    // pino: numbers for a level and a time
    let pino = info(r#"{"level":50,"time":1798221738123,"pid":7,"msg":"it broke"}"#);
    assert_eq!((pino.level, pino.text.as_str()), (Level::Error, "it broke"));
    assert_eq!(fields(&pino), [("pid", "7")]);
    // its error is the message of one that has no other
    let bare = info(r#"{"level":"error","err":"timed out","try":3}"#);
    assert_eq!(
        (bare.text.as_str(), fields(&bare)),
        ("timed out", vec![("try", "3")])
    );
    for line in [r#"{"a":1}"#, "{not json}", r#"{"level":"info"}"#] {
        reads(line, Level::Info, line);
    }
}

#[test]
fn a_logfmt_line_is_its_message_and_its_fields() {
    let reading = info(
        r#"time=2026-12-25T15:02:18.015-03:00 level=WARN source=http.go:602 msg="cannot \"reach\" it" target=https://example.com/?a=b err="dial: no route" id="#,
    );
    assert_eq!(
        (reading.level, reading.text.as_str()),
        (Level::Warn, r#"cannot "reach" it"#)
    );
    assert_eq!(
        fields(&reading),
        [
            ("source", "http.go:602"),
            ("target", "https://example.com/?a=b"),
            ("err", "dial: no route"),
        ]
    );
    // passed on by a program that puts a level of its own before it
    for (line, level, other) in [
        (r#"INFO level=error msg="it broke""#, Level::Error, "INFO"),
        (r#"ERROR level=info msg="it broke""#, Level::Error, "info"),
    ] {
        let both = info(line);
        assert_eq!((both.level, both.text.as_str()), (level, "it broke"));
        assert_eq!(fields(&both), [("level", other)], "{line}");
    }
    let same = info(r#"WARN level=warning msg="it creaks""#);
    assert_eq!((same.level, fields(&same)), (Level::Warn, vec![]));
    // pairs with no message are just text
    let line = "dev=/dev/disk1 result=0 repairs=0";
    reads(line, Level::Info, line);
}

#[test]
fn pairs_after_a_loggers_message_are_fields() {
    let slog = info("2026/12/25 15:02:18 INFO Received a push method=POST path=/api/pushes");
    assert_eq!(slog.text, "Received a push");
    assert_eq!(fields(&slog), [("method", "POST"), ("path", "/api/pushes")]);

    let tracing = info(
        r#"2026-12-25T18:02:18.000500Z  INFO vector::app: Loading. paths=["/etc/a b", "/c"] api=false"#,
    );
    assert_eq!(tracing.text, "Loading.");
    assert_eq!(
        fields(&tracing),
        [
            ("target", "vector::app"),
            ("paths", r#"["/etc/a b", "/c"]"#),
            ("api", "false"),
        ]
    );
    // zerolog, with an error and no message
    let bare = info(r#"2026-12-25T18:02:18Z ERR  error="stream canceled" conn=3"#);
    assert_eq!(
        (bare.level, bare.text.as_str()),
        (Level::Error, "stream canceled")
    );
    assert_eq!(fields(&bare), [("conn", "3")]);

    for text in [
        "connecting to 127.0.0.1:7 (tls=false)",
        "timeout opening it; online=no, seen=recent, last=5m",
        "wrote 4 buffers; write=0.3 s, sync=0.1 s; lsn=0/6E, redo lsn=0/6D",
        "at t=17981; retiring what is older",
        "GET /search?q=a",
    ] {
        reads(&format!("INFO {text}"), Level::Info, text);
    }
    // nothing says a logger wrote this one
    reads(
        "disconnect ehlo=1 quit=1",
        Level::Info,
        "disconnect ehlo=1 quit=1",
    );
}

#[test]
fn what_loggers_put_before_the_message_is_a_field() {
    for (line, level, text, beside) in [
        (
            "[2026-12-25T18:02:18Z WARN  web::live] no answer",
            Level::Warn,
            "no answer",
            vec![("target", "web::live")],
        ),
        (
            "[2026-12-25 15:02:18] [--------] [warn ] [monitor.go:100] no answer",
            Level::Warn,
            "no answer",
            vec![("source", "monitor.go:100")],
        ),
        (
            "Dec 25 15:02:18 lab syslogd[90]: ASL statistics",
            Level::Info,
            "ASL statistics",
            vec![("process", "syslogd"), ("pid", "90")],
        ),
        (
            "2026-12-25 15:02:18-03 elsewhere updated[512]: up to date",
            Level::Info,
            "up to date",
            vec![
                ("host", "elsewhere"),
                ("process", "updated"),
                ("pid", "512"),
            ],
        ),
        (
            "2026-12-25 15:02:18.610|DEBUG   |CA            |7  |  Path Length: 1\n",
            Level::Debug,
            "Path Length: 1",
            vec![("component", "CA"), ("channel", "7")],
        ),
        (
            "daemon-1  | [12/25 15:02:18] [\u{1b}[32mINFO\u{1b}[39m] Welcome",
            Level::Info,
            "Welcome",
            vec![("container", "daemon-1")],
        ),
        (
            "E1225 15:02:18.123456    4121 proxier.go:12] no rules",
            Level::Error,
            "no rules",
            vec![("pid", "4121"), ("source", "proxier.go:12")],
        ),
        (
            "2026-12-25T15:02:18.720-03:00  WARN 88 --- [Player] [  main] a.b.Config   : no key",
            Level::Warn,
            "no key",
            vec![
                ("pid", "88"),
                ("app", "Player"),
                ("thread", "main"),
                ("logger", "a.b.Config"),
            ],
        ),
        (
            "[77] ERROR:  relation \"a\" does not exist",
            Level::Error,
            "relation \"a\" does not exist",
            vec![("pid", "77")],
        ),
    ] {
        let reading = info(line);
        assert_eq!(
            (reading.level, reading.text.as_str()),
            (level, text),
            "{line}"
        );
        assert_eq!(fields(&reading), beside, "{line}");
    }
}

#[test]
fn an_access_log_loses_only_its_time() {
    let line = |time: &str| format!(r#"192.0.2.7 - - [{time}] "GET / HTTP/1.1" 200 15"#);
    reads(
        &line("25/Dec/2026:18:02:18 +0000"),
        Level::Info,
        r#"192.0.2.7 - - "GET / HTTP/1.1" 200 15"#,
    );
    let late = line("25/Dec/2026:11:40:18 +0000");
    reads(&late, Level::Info, &late);
}

#[test]
fn a_shells_trace_is_debug() {
    reads("+ chmod -R u=rwX out", Level::Debug, "+ chmod -R u=rwX out");
    reads("++ find accounts", Level::Debug, "++ find accounts");
    reads("+1 from the reviewer", Level::Info, "+1 from the reviewer");
}

#[test]
fn a_line_that_carries_on_another_says_so() {
    for line in [
        "    at src/auth/mod.rs:31",
        "\tat java.base/java.util.Arrays.copyOf(Arrays.java:3537)",
        "at Object.<anonymous> (/srv/app.js:3:9)",
        "Caused by: java.io.IOException: closed",
        "  File \"/srv/app.py\", line 3, in main",
        "}",
        "DETAIL:  Key (id)=(1) already exists.",
    ] {
        let reading = info(line);
        assert!(reading.more, "{line}");
        assert_eq!(reading.text, line);
    }
    assert!(info("[77] STATEMENT:  select 1").more);
    for line in [
        "Traceback (most recent call last):",
        "at least 3 of them",
        "at 10:30 the backup started",
        " r3 : a password is required",
        "  2026-12-25T18:02:18Z ERROR auth: failed",
        "  WARN it creaks",
    ] {
        assert!(!info(line).more, "{line}");
    }
}

#[test]
fn a_line_that_says_nothing_is_left_out() {
    for line in [
        "",
        "  \r",
        "\u{1b}[0m",
        r#"2026/12/25 15:02:18 [RATELIMIT] format("derp-%d is gone") (2 dropped)"#,
    ] {
        assert_eq!(filed(Some(Level::Info), line), None, "{line:?}");
    }
    reads(
        "\u{1b}]0;title\u{7}\u{1b}[1;32mdone\u{1b}[0m  \r",
        Level::Info,
        "done",
    );
    reads("\u{1b}]8;;a\u{1b}\\done", Level::Info, "done");
    // a title that is never closed hides nothing
    reads("\u{1b}]0;it is done", Level::Info, "]0;it is done");
}

#[test]
fn whatever_a_line_holds_it_reads() {
    // cut anywhere, a line is still read, as long as it is not blank
    for line in [
        "[2026-12-25T18:02:18Z WARN  web::live] é = ü",
        r#"time=2026-12-25T15:02:18-03:00 level=INFO msg="a \" b" c=[1, {"d": 2}] é=ü"#,
        "2026-12-25 15:02:18.610|DEBUG   |CA ü      |7  |  é",
        "Fri Dec 25 15:02:18 2026 é[7]: <3> ü=\"",
        r#"é-1  | {"level":"info","msg":"ü"}"#,
        "ERROR [\u{3000}err] é",
    ] {
        for (at, _) in line.char_indices() {
            for part in [&line[..at], &line[at..]] {
                assert_eq!(
                    filed(None, part).is_none(),
                    part.trim().is_empty(),
                    "{part:?}"
                );
            }
        }
    }
}

/// reads the lines of a file and writes what they say beside it, to look
/// through and to time:
///
/// ```text
/// PHOEBE_LINES=lines.json cargo test --release read_a_file -- --ignored --nocapture
/// ```
///
/// the file holds `[[machine, unit, null, [[ns, level or null, line], …]], …]`,
/// and what they say goes to `lines.json.read`, a JSON object a line
#[test]
#[ignore = "reads the file PHOEBE_LINES names"]
fn read_a_file() {
    type Stream = (
        String,
        String,
        Option<String>,
        Vec<(i64, Option<String>, String)>,
    );
    let path = std::env::var("PHOEBE_LINES").expect("PHOEBE_LINES names a file");
    let streams: Vec<Stream> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let written: Vec<(&str, Written)> = streams
        .iter()
        .flat_map(|(machine, unit, _, lines)| {
            lines.iter().map(move |(ns, level, line)| {
                let written = Written {
                    line,
                    at: Ms(ns / 1_000_000),
                    machine,
                    filed: level.as_deref().map(crate::web::live::loki::level),
                };
                (unit.as_str(), written)
            })
        })
        .collect();
    let rounds = 50;
    let begun = std::time::Instant::now();
    for _ in 0..rounds {
        for (_, written) in &written {
            std::hint::black_box(read(*written));
        }
    }
    let each = begun.elapsed() / (rounds * written.len() as u32);
    println!("{} lines, {each:?} each", written.len());

    let mut out = String::new();
    for (unit, written) in written {
        let reading = read(written);
        out += &serde_json::json!({
            "machine": written.machine,
            "unit": unit,
            "filed": written.filed,
            "line": written.line,
            "level": reading.as_ref().map(|reading| reading.level),
            "text": reading.as_ref().map(|reading| &reading.text),
            "fields": reading.as_ref().map(|reading| &reading.fields),
            "more": reading.as_ref().map(|reading| reading.more),
        })
        .to_string();
        out.push('\n');
    }
    std::fs::write(format!("{path}.read"), out).unwrap();
}
