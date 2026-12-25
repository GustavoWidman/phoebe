//! the simulated fleet, read through the site as the web app reads it

use axum::http::StatusCode;
use serde_json::Value;

use super::{Events, get, json, seek, simulated};
use crate::web::fixture::{SETTLED, START};

const MINUTE: i64 = 60_000;

/// 15:42 BRT on 2026-11-25 plus `hours:minutes:seconds`, in epoch ms
fn brt(hours: i64, minutes: i64, seconds: i64) -> i64 {
    START + ((hours - 15) * 3600 + (minutes - 42) * 60 + seconds) * 1000
}

/// seconds after the start at which the fleet is all clear
fn settled() -> f64 {
    ((SETTLED - START) / 1000 + 60) as f64
}

fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn rules(alerts: &Value, state: &str) -> Vec<String> {
    alerts
        .as_array()
        .unwrap()
        .iter()
        .filter(|alert| alert["state"]["kind"] == state)
        .map(|alert| alert["rule"].as_str().unwrap().to_owned())
        .collect()
}

async fn fleet(router: &axum::Router) -> Value {
    let mut stream = Events::open(router, "/api/stream").await;
    let message = stream.next().await;
    assert_eq!(message.event, "fleet");
    message.data
}

/// who fails `target` of `service`, by node
fn failing(snapshot: &Value, service: &str, target: &str) -> Vec<String> {
    let probes = &named(&snapshot["services"], service)["probes"];
    let probe = probes
        .as_array()
        .unwrap()
        .iter()
        .find(|probe| probe["target"] == target)
        .unwrap();
    probe["views"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|view| view["ok"] == false)
        .map(|view| view["node"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_timeline_starts_with_the_prototypes_fleet() {
    let router = simulated();
    let snapshot = fleet(&router).await;

    assert_eq!(snapshot["pulse"]["at"], START);
    assert_eq!(
        rules(&snapshot["alerts"], "firing"),
        ["UnitFailed", "CertExpiring"]
    );
    assert_eq!(rules(&snapshot["alerts"], "resolved"), ["DiskAlmostFull"]);
    let severities: Vec<&Value> = snapshot["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| &alert["severity"])
        .collect();
    assert_eq!(severities, ["page", "info", "page"]);

    let oracle = named(&snapshot["machines"], "oracle-1");
    assert_eq!(
        oracle["state"]["units"]["failed"][0]["name"],
        "lavalink.service"
    );
    assert_eq!(
        named(&snapshot["services"], "lavalink")["unit"]["state"],
        "failed"
    );
    for desktop in ["laptop-mac", "desktop-nixos"] {
        let machine = named(&snapshot["machines"], desktop);
        assert_eq!(machine["state"]["kind"], "resting", "{desktop}");
        assert_eq!(machine["always_on"], false);
    }
    for server in ["altar", "lab", "oracle-1", "oracle-2"] {
        assert_eq!(named(&snapshot["machines"], server)["state"]["kind"], "up");
    }
    assert_eq!(
        failing(&snapshot, "portfolio", "https://r3dlust.com"),
        ["lab"]
    );
    assert_eq!(
        failing(&snapshot, "portfolio", "https://blog.r3dlust.com"),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn the_fleet_settles_all_clear() {
    let router = simulated();
    seek(&router, settled()).await;
    let snapshot = fleet(&router).await;

    assert_eq!(rules(&snapshot["alerts"], "firing"), Vec::<String>::new());
    assert_eq!(
        rules(&snapshot["alerts"], "resolved"),
        ["CertExpiring", "UnitFailed", "DiskAlmostFull"]
    );
    for service in snapshot["services"].as_array().unwrap() {
        for probe in service["probes"].as_array().unwrap() {
            for view in probe["views"].as_array().unwrap() {
                assert_eq!(
                    view["ok"], true,
                    "{} from {}",
                    probe["target"], view["node"]
                );
            }
        }
        if !service["unit"].is_null() {
            assert_eq!(service["unit"]["state"], "active", "{}", service["name"]);
        }
    }
    assert_eq!(
        named(&snapshot["machines"], "laptop-mac")["state"]["kind"],
        "up"
    );
    assert_eq!(
        named(&snapshot["machines"], "desktop-nixos")["state"]["kind"],
        "resting"
    );
}

/// everything a browser could ask at one moment
async fn everything(router: &axum::Router) -> Vec<Value> {
    let alert = fleet(router).await["alerts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    vec![
        fleet(router).await,
        json(router, "/api/trends").await,
        json(router, "/api/charts?of=fleet&range=1h").await,
        json(router, "/api/charts?of=machine:oracle-1&range=6h").await,
        json(router, "/api/charts?of=service:oracle-2/mail&range=30d").await,
        json(router, "/api/logs?machine=lab&limit=200").await,
        json(router, "/api/alerts?range=7d").await,
        json(router, &format!("/api/alerts/{alert}")).await,
    ]
}

#[tokio::test]
async fn a_moment_looks_the_same_however_the_clock_got_there() {
    let direct = simulated();
    seek(&direct, 900.0).await;
    let roundabout = simulated();
    seek(&roundabout, 2_000.0).await;
    seek(&roundabout, 300.0).await;
    seek(&roundabout, 900.0).await;

    assert_eq!(everything(&direct).await, everything(&roundabout).await);
}

#[tokio::test]
async fn a_seek_reaches_an_open_stream() {
    let router = simulated();
    let mut stream = Events::open(&router, "/api/stream").await;
    assert_eq!(stream.next().await.data["pulse"]["at"], START);

    // ten minutes on, lab reaches r3dlust.com again and lavalink runs
    seek(&router, 600.0).await;
    let change = stream.next().await;
    assert_eq!(change.event, "change");
    let changed: Vec<&str> = change.data["services"]
        .as_array()
        .unwrap()
        .iter()
        .map(|service| service["name"].as_str().unwrap())
        .collect();
    assert_eq!(changed, ["lavalink", "portfolio"]);
    assert!(change.data["nodes"].is_null(), "the nodes are as they were");

    let pulse = stream.next().await;
    assert_eq!(pulse.event, "pulse");
    assert_eq!(pulse.data["at"], START + 10 * MINUTE);
    assert_eq!(
        fleet(&router).await["pulse"]["machines"],
        pulse.data["machines"]
    );
}

#[tokio::test]
async fn the_pulse_has_what_answers_and_only_what_it_has() {
    let router = simulated();
    let pulse = &fleet(&router).await["pulse"];
    let machines = pulse["machines"].as_object().unwrap();
    // both desktops rest
    assert_eq!(
        machines.keys().collect::<Vec<_>>(),
        ["altar", "lab", "oracle-1", "oracle-2"]
    );
    assert!(machines["lab"]["temp"].is_number());
    assert!(
        machines["oracle-1"].get("temp").is_none(),
        "a virtual machine has no sensor"
    );

    let latency = pulse["latency"].as_object().unwrap();
    assert!(latency["oracle-2/mail"].is_number());
    assert!(!latency.contains_key("oracle-1/lavalink"), "no probes");
    assert!(!latency.contains_key("oracle-1/norn"), "a heartbeat only");
}

#[tokio::test]
async fn a_machine_lists_its_volumes() {
    let router = simulated();
    let snapshot = fleet(&router).await;
    let mounts = |machine: &str| -> Vec<String> {
        named(&snapshot["machines"], machine)["state"]["volumes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|volume| volume["mount"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(mounts("lab"), ["/", "/mnt/archive"]);
    assert_eq!(mounts("altar"), ["/"]);
}

/// the lines of `metric` in an answer of `/api/charts`
fn drawn<'a>(charts: &'a Value, metric: &str) -> &'a Vec<Value> {
    charts["charts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|chart| chart["metric"] == metric)
        .unwrap_or_else(|| panic!("no {metric}"))["lines"]
        .as_array()
        .unwrap()
}

fn metrics(charts: &Value) -> Vec<&str> {
    charts["charts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chart| chart["metric"].as_str().unwrap())
        .collect()
}

/// the moment of each point of an answer of `/api/charts`
fn moments(charts: &Value) -> Vec<i64> {
    let (from, step) = (&charts["from"], &charts["step_ms"]);
    (0..charts["points"].as_i64().unwrap())
        .map(|i| from.as_i64().unwrap() + i * step.as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn a_machines_charts_come_in_one_answer() {
    let router = simulated();
    let lab = json(&router, "/api/charts?of=machine:lab&range=1h").await;
    assert_eq!(
        metrics(&lab),
        ["cpu", "mem", "swap", "disk", "load", "net", "io", "temp"]
    );
    let moments = moments(&lab);
    assert_eq!(moments.len(), 240);
    assert_eq!(moments[0], START - 60 * MINUTE + 15_000);
    assert_eq!(*moments.last().unwrap(), START);
    for (metric, names) in [
        ("cpu", vec!["cpu"]),
        ("net", vec!["rx", "tx"]),
        ("io", vec!["read", "write"]),
    ] {
        let lines = drawn(&lab, metric);
        let named: Vec<&Value> = lines.iter().map(|line| &line["name"]).collect();
        assert_eq!(named, names);
        for line in lines {
            assert_eq!(line["values"].as_array().unwrap().len(), 240);
        }
    }

    // a virtual machine has no sensor, and the laptop no swap
    let oracle = json(&router, "/api/charts?of=machine:oracle-1&range=1h").await;
    assert!(!metrics(&oracle).contains(&"temp"));
    let laptop = json(&router, "/api/charts?of=machine:laptop-mac&range=6h").await;
    assert!(!metrics(&laptop).contains(&"swap"));
}

#[tokio::test]
async fn a_resting_machine_has_no_values() {
    let router = simulated();
    let charts = json(&router, "/api/charts?of=machine:laptop-mac&range=6h").await;
    let asleep = brt(13, 5, 0);
    let values = drawn(&charts, "mem")[0]["values"].as_array().unwrap();
    for (at, value) in moments(&charts).into_iter().zip(values) {
        assert_eq!(value.is_null(), at >= asleep, "at {at}");
    }
}

#[tokio::test]
async fn the_fleets_charts_have_a_line_per_machine() {
    let router = simulated();
    let charts = json(&router, "/api/charts?of=fleet&range=24h").await;
    assert_eq!(charts["of"], "fleet");
    assert_eq!(metrics(&charts), ["cpu", "mem", "disk", "load", "net"]);
    for metric in metrics(&charts) {
        let named: Vec<&Value> = drawn(&charts, metric)
            .iter()
            .map(|line| &line["name"])
            .collect();
        assert_eq!(
            named,
            [
                "altar",
                "desktop-nixos",
                "lab",
                "laptop-mac",
                "oracle-1",
                "oracle-2"
            ]
        );
    }
}

#[tokio::test]
async fn a_latency_line_tells_when_its_node_failed() {
    let router = simulated();
    let charts = json(
        &router,
        "/api/charts?of=service:oracle-2/portfolio&range=1h",
    )
    .await;
    let lost = brt(15, 21, 2);
    let moments = moments(&charts);
    let latency = drawn(&charts, "latency");
    assert_eq!(latency.len(), 4);
    for line in latency {
        if line["name"] != "lab" {
            assert!(line.get("failing").is_none(), "{}", line["name"]);
            continue;
        }
        for (at, value) in moments.iter().zip(line["values"].as_array().unwrap()) {
            assert_eq!(value.is_null(), *at >= lost, "at {at}");
        }
        let before = moments.iter().rfind(|at| **at < lost).unwrap();
        assert_eq!(line["failing"], serde_json::json!([[before, START]]));
    }

    // a service without probes has nothing to chart
    let lavalink = json(&router, "/api/charts?of=service:oracle-1/lavalink&range=1h").await;
    assert_eq!(lavalink["charts"], serde_json::json!([]));
}

#[tokio::test]
async fn charts_asked_for_within_a_step_share_their_grid() {
    let router = simulated();
    let path = "/api/charts?of=machine:lab&range=30d";
    let first = json(&router, path).await;
    assert_eq!(first["points"], 240);
    assert_eq!(first["step_ms"], 3 * 60 * MINUTE);
    seek(&router, 300.0).await;
    assert_eq!(json(&router, path).await, first);
}

#[tokio::test]
async fn charts_cover_the_range_a_browser_names() {
    let router = simulated();
    let asked = |from: i64, to: i64| format!("/api/charts?of=machine:lab&from={from}&to={to}");
    let (from, to) = (brt(9, 0, 7), brt(12, 0, 7));
    let charts = json(&router, &asked(from, to)).await;
    let moments = moments(&charts);
    let step = charts["step_ms"].as_i64().unwrap();
    assert!((180..=250).contains(&moments.len()), "{}", moments.len());
    assert!(moments[0] >= from && moments[0] - from < step);
    let last = *moments.last().unwrap();
    assert!(last <= to && to - last < step);
    assert!(moments.iter().all(|at| at % step == 0));

    let day = 24 * 60 * MINUTE;
    for (from, to) in [
        (START - 4 * MINUTE, START),
        (START, START - 60 * MINUTE),
        (START - 91 * day, START),
        (START - 60 * MINUTE, START + 5 * MINUTE),
        (i64::MIN, START),
        (i64::MIN, i64::MAX),
    ] {
        let (status, reason) = get(&router, &asked(from, to)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{from} to {to}: {reason}");
    }
}

#[tokio::test]
async fn a_chart_that_cannot_exist_is_refused() {
    let router = simulated();
    for (query, status) in [
        ("of=lab&range=1h", StatusCode::BAD_REQUEST),
        // a service is its machine and its name
        ("of=service:mail&range=1h", StatusCode::BAD_REQUEST),
        ("of=service:lab/mail&range=1h", StatusCode::NOT_FOUND),
        ("of=machine:nowhere&range=1h", StatusCode::NOT_FOUND),
        ("of=machine:lab", StatusCode::BAD_REQUEST),
        ("of=machine:lab&range=2h", StatusCode::BAD_REQUEST),
        ("of=machine:lab&from=1", StatusCode::BAD_REQUEST),
        (
            "of=machine:lab&range=1h&from=1&to=2",
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let path = format!("/api/charts?{query}");
        assert_eq!(get(&router, &path).await.0, status, "{query}");
    }
}

#[tokio::test]
async fn trends_are_a_day_in_half_hours() {
    let router = simulated();
    let trends = json(&router, "/api/trends").await;
    let half_hour = 30 * MINUTE;
    assert_eq!(trends["step_ms"], half_hour);
    // it is 15:42, so the last bucket began at 15:30
    assert_eq!(trends["from"], brt(15, 30, 0) - 47 * half_hour);
    let lists = |item: &Value, keys: &[&str]| {
        for key in keys {
            assert_eq!(item[key].as_array().unwrap().len(), 48, "{key}");
        }
    };
    for machine in trends["machines"].as_array().unwrap() {
        lists(machine, &["up", "cpu", "mem", "net"]);
    }
    for service in trends["services"].as_array().unwrap() {
        lists(service, &["up", "latency"]);
    }
    let last = |item: &Value, key: &str| item[key][47].as_f64();

    let laptop = named(&trends["machines"], "laptop-mac");
    assert_eq!(last(laptop, "up"), Some(0.0));
    assert_eq!(last(laptop, "cpu"), None);
    // one of portfolio's four probes fails from one of four nodes
    let portfolio = named(&trends["services"], "portfolio");
    assert_eq!(last(portfolio, "up"), Some(0.9375));
    assert!(last(portfolio, "latency").is_some());
    // lavalink has a unit and no probes, norn neither
    assert_eq!(
        last(named(&trends["services"], "lavalink"), "up"),
        Some(0.0)
    );
    assert_eq!(last(named(&trends["services"], "norn"), "up"), None);
}

fn texts(page: &Value) -> Vec<String> {
    page["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| format!("{} {} {}", line["at"], line["machine"], line["text"]))
        .collect()
}

#[tokio::test]
async fn pages_of_logs_follow_on_without_gaps() {
    let router = simulated();
    let whole = json(&router, "/api/logs?limit=120").await;
    let first = json(&router, "/api/logs?limit=60").await;
    let before = first["before"].as_str().unwrap();
    let second = json(&router, &format!("/api/logs?limit=60&before={before}")).await;

    let paged: Vec<String> = texts(&first).into_iter().chain(texts(&second)).collect();
    assert_eq!(paged, texts(&whole));
    let times: Vec<i64> = whole["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["at"].as_i64().unwrap())
        .collect();
    assert!(
        times.windows(2).all(|pair| pair[0] >= pair[1]),
        "newest first"
    );
    assert!(times[0] <= START);
}

#[tokio::test]
async fn logs_narrow_to_what_is_asked() {
    let router = simulated();
    let oom = json(&router, "/api/logs?machine=oracle-1&q=outofmemoryerror").await;
    assert_eq!(oom["lines"].as_array().unwrap().len(), 5);
    assert!(oom.get("before").is_none());
    for line in oom["lines"].as_array().unwrap() {
        assert_eq!(line["level"], "error");
        assert_eq!(line["unit"], "lavalink.service");
    }

    let lavalink = json(&router, "/api/logs?service=oracle-1/lavalink&limit=1000").await;
    let units: std::collections::BTreeSet<&str> = lavalink["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["unit"].as_str().unwrap())
        .collect();
    assert_eq!(units, ["lavalink.service"].into());

    // a service with no unit is the lines that name its hosts
    let portfolio = json(
        &router,
        "/api/logs?service=oracle-2/portfolio&machine=oracle-2&limit=5",
    )
    .await;
    for line in portfolio["lines"].as_array().unwrap() {
        assert!(line.to_string().contains("r3dlust.com"), "{line}");
    }

    assert_eq!(
        get(&router, "/api/logs?machine=nowhere").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(
            &router,
            "/api/logs?service=oracle-2/mail&unit=postfix.service"
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get(&router, "/api/logs?service=oracle-2/mail&machine=lab")
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get(&router, "/api/logs?service=mail").await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get(&router, "/api/logs?service=lab/mail").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_tail_sends_the_lines_the_clock_passes() {
    let router = simulated();
    let mut tail = Events::open(&router, "/api/logs/tail?machine=lab").await;
    seek(&router, 120.0).await;

    let message = tail.next().await;
    assert_eq!(message.event, "lines");
    let tailed: Vec<String> = texts(&message.data).into_iter().rev().collect();

    let logs = json(&router, "/api/logs?machine=lab&limit=1000").await;
    let arrived: Vec<String> = logs["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|line| line["at"].as_i64().unwrap() > START)
        .map(|line| format!("{} {} {}", line["at"], line["machine"], line["text"]))
        .collect();
    assert!(!arrived.is_empty());
    assert_eq!(tailed, arrived);
}

fn lines(answer: &Value) -> &Vec<Value> {
    answer["lines"].as_array().unwrap()
}

#[tokio::test]
async fn a_level_is_the_least_severe_wanted() {
    let router = simulated();
    for (level, admitted) in [
        ("error", vec!["error"]),
        ("warn", vec!["error", "warn"]),
        ("info", vec!["error", "warn", "info"]),
        ("debug", vec!["error", "warn", "info", "debug"]),
    ] {
        let page = json(&router, &format!("/api/logs?level={level}&limit=1000")).await;
        let shown: std::collections::BTreeSet<&str> = lines(&page)
            .iter()
            .map(|line| line["level"].as_str().unwrap())
            .collect();
        assert_eq!(shown, admitted.into_iter().collect(), "{level}");
    }
    assert_eq!(
        get(&router, "/api/logs?level=loud").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn picks_take_several_and_leave_out() {
    let router = simulated();
    let machines = |page: &Value| -> std::collections::BTreeSet<String> {
        lines(page)
            .iter()
            .map(|line| line["machine"].as_str().unwrap().to_owned())
            .collect()
    };
    let two = json(&router, "/api/logs?machine=lab,oracle-1&limit=300").await;
    assert_eq!(machines(&two), ["lab".to_owned(), "oracle-1".into()].into());
    let rest = json(&router, "/api/logs?machine=!lab,!oracle-1&limit=300").await;
    assert!(!machines(&rest).contains("lab") && machines(&rest).contains("oracle-2"));
    let quiet = json(&router, "/api/logs?machine=lab&unit=!taproot.service").await;
    assert!(
        lines(&quiet)
            .iter()
            .all(|line| line["unit"] != "taproot.service")
    );
    // a darwin unit goes back in as it came out, or as launchd's label
    let file = json(&router, "/api/logs?unit=/var/log/coeusd.log&limit=20").await;
    let label = json(&router, "/api/logs?unit=org.nixos.coeusd&limit=20").await;
    assert!(!lines(&file).is_empty());
    assert_eq!(file, label);
}

#[tokio::test]
async fn a_search_takes_words_phrases_and_expressions() {
    let router = simulated();
    let found = |q: &'static str| {
        let router = router.clone();
        async move {
            let page = json(&router, &format!("/api/logs?raw=1&limit=1000&q={q}")).await;
            lines(&page)
                .iter()
                .map(|line| line["text"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    // every word, in any order and case
    let both = found("LOST%20peer").await;
    assert!(!both.is_empty());
    assert!(
        both.iter()
            .all(|text| text.contains("lost") && text.contains("peer"))
    );
    assert_eq!(found("%22lost%20peer%22").await, Vec::<String>::new());
    let one = found("peer%20-lost").await;
    assert!(!one.is_empty() && one.iter().all(|text| !text.contains("lost")));
    let expression = found("/port%203%5Cd%7B4%7D%20/").await;
    assert!(!expression.is_empty());
    assert!(expression.iter().all(|text| text.contains("port 3")));

    let (status, reason) = get(&router, "/api/logs?q=/a(b/").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        reason.to_string().contains("not a regular expression"),
        "{reason}"
    );
}

#[tokio::test]
async fn a_programs_fields_stand_beside_its_message() {
    let router = simulated();
    let page = json(&router, "/api/logs?unit=heimdall.service&limit=1").await;
    let line = &lines(&page)[0];
    assert_eq!(line["text"], "request finished");
    assert_eq!(line["fields"][0], serde_json::json!(["http.method", "GET"]));
    let raw = json(&router, "/api/logs?unit=heimdall.service&limit=1&raw=1").await;
    let written = &lines(&raw)[0];
    assert!(
        written["text"]
            .as_str()
            .unwrap()
            .starts_with(r#"{"timestamp":"#)
    );
    assert_eq!(written["id"], line["id"]);
    assert!(written.get("fields").is_none());
}

#[tokio::test]
async fn a_stack_trace_carries_on_its_error_in_order() {
    let router = simulated();
    let page = json(
        &router,
        "/api/logs?service=oracle-1/lavalink&level=error&limit=6",
    )
    .await;
    let trace: Vec<(&str, bool)> = lines(&page)
        .iter()
        .rev()
        .map(|line| (line["text"].as_str().unwrap(), line["more"] == true))
        .collect();
    assert!(trace[0].0.starts_with("java.lang.OutOfMemoryError") && !trace[0].1);
    assert!(trace[1].0.contains("Arrays.copyOf") && trace[5].0.contains("12 more"));
    assert!(trace[1..].iter().all(|(_, more)| *more));
}

#[tokio::test]
async fn a_page_keeps_to_its_time_and_says_how_far_it_looked() {
    let router = simulated();
    let (from, to) = (START - 30 * MINUTE, START - 20 * MINUTE);
    let page = json(
        &router,
        &format!("/api/logs?from={from}&to={to}&limit=1000"),
    )
    .await;
    assert!(!lines(&page).is_empty());
    for line in lines(&page) {
        assert!((from..to).contains(&line["at"].as_i64().unwrap()));
    }
    assert_eq!(page["searched_to"], from);
    assert!(page.get("before").is_none());
}

#[tokio::test]
async fn a_line_is_shown_among_its_units_own() {
    let router = simulated();
    let unit = "machine=oracle-1&unit=heimdall.service";
    let page = json(&router, &format!("/api/logs?{unit}&limit=9")).await;
    let id = lines(&page)[4]["id"].as_str().unwrap();
    let context = json(&router, &format!("/api/logs/around?id={id}&{unit}&n=3")).await;
    assert_eq!(context["line"], lines(&page)[4]);
    assert_eq!(context["newer"].as_array().unwrap()[..], lines(&page)[1..4]);
    assert_eq!(context["older"].as_array().unwrap()[..], lines(&page)[5..8]);
    let elsewhere = format!("/api/logs/around?id={id}&machine=lab&unit=heimdall.service");
    assert_eq!(get(&router, &elsewhere).await.0, StatusCode::NOT_FOUND);
    let nonsense = format!("/api/logs/around?id=x&{unit}");
    assert_eq!(get(&router, &nonsense).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_volume_counts_the_lines_a_page_shows() {
    let router = simulated();
    let (from, to) = (START - 60 * MINUTE, START);
    let span = format!("from={from}&to={to}");
    let total = |counts: &Value| -> u64 {
        counts
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap())
            .sum()
    };
    for filters in ["", "&machine=oracle-1", "&q=lavalink", "&level=warn"] {
        let volume = json(&router, &format!("/api/logs/volume?{span}{filters}")).await;
        let page = json(&router, &format!("/api/logs?{span}{filters}&limit=1000")).await;
        let shown = |level: &str| {
            lines(&page)
                .iter()
                .filter(|line| line["level"] == level)
                .count() as u64
        };
        assert_eq!(volume["from"], from);
        assert_eq!(total(&volume["error"]), shown("error"), "{filters}");
        assert_eq!(total(&volume["warn"]), shown("warn"), "{filters}");
        assert_eq!(
            total(&volume["other"]),
            shown("info") + shown("debug"),
            "{filters}"
        );
        assert!((60..=120).contains(&volume["other"].as_array().unwrap().len()));
    }
    for refused in [
        "/api/logs/volume".to_owned(),
        format!("/api/logs/volume?from={to}&to={from}"),
        format!("/api/logs/volume?from=0&to={to}"),
    ] {
        assert_eq!(
            get(&router, &refused).await.0,
            StatusCode::BAD_REQUEST,
            "{refused}"
        );
    }
}

#[tokio::test]
async fn every_unit_that_writes_is_a_source() {
    let router = simulated();
    let sources = json(&router, "/api/logs/sources").await;
    let sources = sources.as_array().unwrap();
    let order: Vec<(&str, std::cmp::Reverse<u64>)> = sources
        .iter()
        .map(|source| {
            let lines = source["lines"].as_u64().unwrap();
            (
                source["machine"].as_str().unwrap(),
                std::cmp::Reverse(lines),
            )
        })
        .collect();
    assert!(order.is_sorted(), "by machine, then by lines");
    let lavalink = sources
        .iter()
        .find(|source| source["unit"] == "lavalink.service")
        .unwrap();
    assert_eq!(lavalink["service"], "lavalink");
    assert!(lavalink["errors"].as_u64().unwrap() >= 5);
}

#[tokio::test]
async fn a_tail_starts_after_the_line_a_page_showed_first() {
    let router = simulated();
    let page = json(&router, "/api/logs?limit=30").await;
    let after = lines(&page)[0]["id"].as_str().unwrap().to_owned();
    // lines arrive between the page and the tail, and after it
    seek(&router, 300.0).await;
    let mut tail = Events::open(&router, &format!("/api/logs/tail?after={after}")).await;
    let missed = tail.next().await.data;
    seek(&router, 600.0).await;
    let arrived = tail.next().await.data;

    let joined: Vec<&Value> = lines(&page)
        .iter()
        .rev()
        .chain(lines(&missed))
        .chain(lines(&arrived))
        .map(|line| &line["id"])
        .collect();
    let whole = json(&router, "/api/logs?limit=1000").await;
    let mut expected: Vec<&Value> = lines(&whole).iter().map(|line| &line["id"]).collect();
    expected.truncate(joined.len());
    expected.reverse();
    assert_eq!(joined, expected);
}

#[tokio::test]
async fn alerts_list_what_fired_within_the_range() {
    let router = simulated();
    let listed = |alerts: Value| -> Vec<String> {
        alerts
            .as_array()
            .unwrap()
            .iter()
            .map(|alert| alert["rule"].as_str().unwrap().to_owned())
            .collect()
    };

    assert_eq!(
        listed(json(&router, "/api/alerts").await),
        ["UnitFailed", "DiskAlmostFull", "CertExpiring"]
    );
    assert_eq!(
        listed(json(&router, "/api/alerts?range=1h").await),
        ["UnitFailed", "CertExpiring"]
    );
    assert_eq!(
        listed(json(&router, "/api/alerts?range=7d").await),
        [
            "UnitFailed",
            "DiskAlmostFull",
            "NodeUnhealthy",
            "CertExpiring"
        ]
    );
}

fn kinds(detail: &Value) -> Vec<String> {
    detail["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["kind"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn an_alert_shows_its_timeline_and_its_chart() {
    let router = simulated();
    let id = json(&router, "/api/alerts").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/api/alerts/{id}");

    let firing = json(&router, &path).await;
    assert_eq!(firing["alert"]["rule"], "UnitFailed");
    assert_eq!(firing["alert"]["seen_by"].as_array().unwrap().len(), 4);
    assert_eq!(
        kinds(&firing),
        [["pending"; 4].as_slice(), &["firing"; 4], &["notified"]].concat()
    );
    assert_eq!(firing["timeline"][8]["by"], "oracle-2");
    assert_eq!(firing["chart"]["of"]["machine"], "oracle-1");
    assert_eq!(metrics(&firing["chart"]), ["mem"]);
    assert_eq!(*moments(&firing["chart"]).last().unwrap(), START);

    seek(&router, settled()).await;
    let resolved = json(&router, &path).await;
    assert_eq!(resolved["alert"]["state"]["kind"], "resolved");
    let tail = &kinds(&resolved)[9..];
    assert_eq!(tail, [["resolved"; 4].as_slice(), &["notified"]].concat());
    assert_eq!(resolved["timeline"][13]["resolved"], true);

    assert_eq!(
        get(&router, "/api/alerts/0000000000000000").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn hello_answers_and_unknown_routes_do_not() {
    let router = simulated();
    let hello = json(&router, "/api/hello").await;
    assert_eq!(hello["schema"], 3);
    assert_eq!(get(&router, "/api/nothing").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_name_on_two_machines_is_two_services() {
    let router = simulated();
    let snapshot = fleet(&router).await;
    let listed: Vec<(&str, &str)> = snapshot["services"]
        .as_array()
        .unwrap()
        .iter()
        .map(|service| {
            (
                service["name"].as_str().unwrap(),
                service["machine"].as_str().unwrap(),
            )
        })
        .collect();
    let mut sorted = listed.clone();
    sorted.sort();
    assert_eq!(listed, sorted, "by name, then by machine");
    let at = |name, machine| listed.iter().position(|id| *id == (name, machine)).unwrap();
    assert_eq!(at("derp", "oracle-2"), at("derp", "oracle-1") + 1);
    assert_eq!(at("norn", "oracle-2"), at("norn", "oracle-1") + 1);

    // derp's certificate alert is the one on oracle-2
    let cert = snapshot["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|alert| alert["rule"] == "CertExpiring")
        .unwrap();
    assert_eq!(
        cert["service"],
        serde_json::json!({"name": "derp", "machine": "oracle-2"})
    );

    // each derp charts its own probe
    let one = json(&router, "/api/charts?of=service:oracle-1/derp&range=1h").await;
    let two = json(&router, "/api/charts?of=service:oracle-2/derp&range=1h").await;
    assert_eq!(one["of"]["service"]["machine"], "oracle-1");
    assert_eq!(two["of"]["service"]["machine"], "oracle-2");
    assert_ne!(one["charts"], two["charts"]);

    // and logs its own machine's lines
    for machine in ["oracle-1", "oracle-2"] {
        let logs = json(
            &router,
            &format!("/api/logs?service={machine}/derp&limit=50"),
        )
        .await;
        let lines = logs["lines"].as_array().unwrap();
        assert!(!lines.is_empty(), "{machine}");
        for line in lines {
            assert_eq!(line["machine"], machine);
            assert_eq!(line["unit"], "tailscale-derper.service");
        }
    }
}
