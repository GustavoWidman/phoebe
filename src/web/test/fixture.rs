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
fn lines<'a>(charts: &'a Value, metric: &str) -> &'a Vec<Value> {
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
        let lines = lines(&lab, metric);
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
    let values = lines(&charts, "mem")[0]["values"].as_array().unwrap();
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
        let named: Vec<&Value> = lines(&charts, metric)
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
    let latency = lines(&charts, "latency");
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
    assert!(oom["before"].is_null());
    for line in oom["lines"].as_array().unwrap() {
        assert_eq!(line["level"], "error");
        assert_eq!(line["unit"], "lavalink.service");
    }

    // systemd's lines about the unit count as the unit's
    let lavalink = json(&router, "/api/logs?service=oracle-1/lavalink&limit=1000").await;
    let units: std::collections::BTreeSet<&str> = lavalink["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["unit"].as_str().unwrap())
        .collect();
    assert_eq!(units, ["lavalink.service", "systemd"].into());

    // a service with no unit is the lines that name its hosts
    let portfolio = json(
        &router,
        "/api/logs?service=oracle-2/portfolio&machine=oracle-2&limit=5",
    )
    .await;
    for line in portfolio["lines"].as_array().unwrap() {
        assert!(
            line["text"].as_str().unwrap().contains("r3dlust.com"),
            "{line}"
        );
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
