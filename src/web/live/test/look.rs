//! one look at the fleet, over HTTP, from stores that answer what the real
//! ones did

use std::{collections::HashMap, path::Path, sync::Arc};

use axum::{
    Router,
    extract::Query,
    http::StatusCode,
    routing::{MethodRouter, get},
};
use serde_json::json;
use tokio::net::TcpListener;

use super::{RECORDED, Recorded};
use crate::web::{
    live::{Live, alerts::EVALUATION, now, prometheus::Labels, promql::Named, registry::Registry},
    query::Refusal,
    wire::{AlertId, AlertState, Fingerprint, Machine, MachineState, Ms},
};

const HOUR: i64 = 3_600_000;
const SUMMARY: &str = "backup.service failed on lab with status 1";

/// what one of the stores does not answer
#[derive(Clone, Copy, PartialEq)]
enum Lacks {
    Nothing,
    Series(Named),
    Alertmanager,
}

/// what fired from two hours ago to an hour ago, as its labels have it
fn labels() -> Labels {
    let labels = [
        ("alertname", "UnitFailed"),
        ("machine", "lab"),
        ("name", "backup.service"),
        ("severity", "info"),
    ];
    labels
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into()
}

fn prometheus(registry: Registry, lacks: Lacks) -> MethodRouter {
    get(
        move |Query(asked): Query<HashMap<String, String>>| async move {
            let query = &asked["query"];
            if query.starts_with("ALERTS{") {
                let (from, to) = (now() - 2 * HOUR, now() - HOUR);
                let values: Vec<_> = (from..=to)
                    .step_by(EVALUATION as usize)
                    .map(|at| json!([at as f64 / 1_000.0, "1"]))
                    .collect();
                let mut metric = labels();
                metric.insert("alertstate".into(), "firing".into());
                let result = json!([{"metric": metric, "values": values}]);
                let data = json!({"resultType": "matrix", "result": result});
                return Ok(json!({"status": "success", "data": data}).to_string());
            }
            let series = Named::TICK
                .into_iter()
                .find(|series| series.promql(&registry, "", 60) == *query)
                .unwrap_or_else(|| panic!("asked {query}"));
            let recorded = format!("prometheus/{}.json", series.name());
            match Path::new(RECORDED).join(&recorded).exists() {
                _ if lacks == Lacks::Series(series) => Err(StatusCode::SERVICE_UNAVAILABLE),
                true => Ok(Recorded::file(&recorded)),
                false => {
                    Ok(r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#.into())
                }
            }
        },
    )
}

/// the notice of the alert, in the journal of lab
async fn loki(Query(asked): Query<HashMap<String, String>>) -> String {
    let said = json!({
        "alert": Fingerprint::of(&labels()),
        "resolved": false,
        "rule": "UnitFailed",
        "summary": SUMMARY,
        "devices": 0,
        "delivered": 0,
    });
    let at = (now() - 2 * HOUR) * 1_000_000;
    let within = |edge: &str| asked[edge].parse::<i64>().unwrap();
    let logged = asked["query"].contains("phoebe-web.service")
        && (within("start")..within("end")).contains(&at);
    let streams = match logged {
        true => json!([{
            "stream": {"machine": "lab", "unit": "phoebe-web.service"},
            "values": [[at.to_string(), format!("notice {said}")]],
        }]),
        false => json!([]),
    };
    json!({"status": "success", "data": {"resultType": "streams", "result": streams}}).to_string()
}

/// the recorded fleet as lab's stores hold it, where altar's do not answer
async fn fleet(lacks: Lacks) -> Arc<Live> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut registry = Recorded::load().registry;
    registry.ports.prometheus = port;
    registry.ports.loki = port;
    registry.ports.alertmanager = port;
    for (name, entry) in &mut registry.machines {
        entry.address = match name.0.as_str() {
            "altar" => "altar.invalid".into(),
            _ => "127.0.0.1".into(),
        };
    }
    let alertmanager = move || async move {
        match lacks {
            Lacks::Alertmanager => Err(StatusCode::SERVICE_UNAVAILABLE),
            _ => Ok("[]"),
        }
    };
    let asked = prometheus(registry.clone(), lacks);
    let router = Router::new()
        .route("/api/v1/query", asked.clone())
        .route("/api/v1/query_range", asked)
        .route("/api/v2/alerts", get(alertmanager))
        .route("/loki/api/v1/query_range", get(loki));
    tokio::spawn(async move { axum::serve(listener, router).await });
    Live::new(registry, "lab".into())
}

#[tokio::test]
async fn one_look_is_the_fleet_and_what_ended_of_late() {
    let live = fleet(Lacks::Nothing).await;
    let snapshot = live.look(24 * HOUR).await.unwrap();
    assert_eq!(snapshot.served_by.0, "lab");
    let up = |machine: &Machine| matches!(machine.state, MachineState::Up { .. });
    assert!(snapshot.machines.iter().all(up));
    assert!(snapshot.pulse.machines["oracle-1"].cpu.is_some());

    let [alert] = snapshot.alerts.as_slice() else {
        panic!("{:?}", snapshot.alerts);
    };
    assert_eq!(alert.summary, SUMMARY);
    let seen_by: Vec<&str> = alert.seen_by.iter().map(|node| &*node.0).collect();
    assert_eq!(seen_by, ["lab", "oracle-1", "oracle-2"]);
    assert!(matches!(alert.state, AlertState::Resolved { .. }));

    // it ended an hour ago
    assert_eq!(live.look(HOUR / 2).await.unwrap().alerts, []);
}

/// one scrape ago altar's Prometheus still answered, as lab's tells
#[tokio::test]
async fn a_node_that_does_not_tell_what_it_fired_has_no_prometheus() {
    let snapshot = fleet(Lacks::Nothing).await.look(24 * HOUR).await.unwrap();
    let silent: Vec<&str> = snapshot
        .nodes
        .iter()
        .filter(|node| !node.prometheus)
        .map(|node| &*node.name.0)
        .collect();
    assert_eq!(silent, ["altar"]);
}

/// a series that is not there reads as nothing being there
#[tokio::test]
async fn a_look_that_misses_something_is_refused() {
    for (lacks, store) in [
        (Lacks::Series(Named::UnitState), "prometheus"),
        (Lacks::Alertmanager, "alertmanager"),
    ] {
        let refusal = fleet(lacks).await.look(24 * HOUR).await.unwrap_err();
        let reason = format!("lab's {store} did not answer all it was asked");
        assert_eq!(refusal, Refusal::Unavailable(reason));
    }
}

#[tokio::test]
async fn an_alert_asked_about_alone_says_what_it_was() {
    let live = fleet(Lacks::Nothing).await;
    let began = Ms(now() - 2 * HOUR);
    live.look(0).await.unwrap();
    let detail = live
        .alert(&AlertId::new(&Fingerprint::of(&labels()), began))
        .await
        .unwrap();
    assert_eq!(detail.alert.summary, SUMMARY);
}
