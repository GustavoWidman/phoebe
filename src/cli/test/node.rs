//! which node a command reads, over nodes whose Loki answers or not

use axum::{Router, http::StatusCode, routing::get};
use tokio::net::TcpListener;

use crate::{
    cli::node::choose,
    web::{
        fixture::Fixture, live::registry::Registry, query::Refusal, ready::Store, wire::Hostname,
    },
};

/// the simulated fleet's registry on `machine`, where the stores of the nodes
/// in `up` answer: every Loki that it is ready, every Prometheus that it is
/// not
async fn registry(machine: &str, up: &[&str]) -> Registry {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let router = Router::new()
        .route("/ready", get(|| async { "ready" }))
        .route(
            "/-/ready",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        );
    tokio::spawn(async move { axum::serve(listener, router).await });

    let mut registry = Fixture::registry().clone();
    registry.machine = machine.into();
    registry.ports.loki = port;
    registry.ports.prometheus = port;
    for (name, entry) in &mut registry.machines {
        entry.address = match up.contains(&name.0.as_str()) {
            true => "127.0.0.1".into(),
            false => format!("{name}.invalid"),
        };
    }
    registry
}

async fn chosen(registry: &Registry, asked: Option<&str>) -> Result<Hostname, Refusal> {
    choose(registry, asked, &[Store::Loki]).await
}

#[tokio::test]
async fn a_node_reads_its_own_stores() {
    let registry = registry("oracle-1", &["altar", "lab", "oracle-1"]).await;
    assert_eq!(chosen(&registry, None).await, Ok("oracle-1".into()));
    assert_eq!(chosen(&registry, Some("lab")).await, Ok("lab".into()));
}

#[tokio::test]
async fn the_first_node_that_answers_stands_in() {
    let up = ["lab", "oracle-2"];
    let node = registry("oracle-1", &up).await;
    assert_eq!(chosen(&node, None).await, Ok("lab".into()));
    let agent = registry("laptop-mac", &up).await;
    assert_eq!(chosen(&agent, None).await, Ok("lab".into()));
}

#[tokio::test]
async fn no_other_node_stands_in_for_one_asked_for() {
    let registry = registry("laptop-mac", &["lab"]).await;
    let refusal = chosen(&registry, Some("altar")).await.unwrap_err();
    assert_eq!(refusal.to_string(), "altar's loki does not answer");
    let refusal = chosen(&registry, Some("laptop-mac")).await.unwrap_err();
    assert_eq!(
        refusal.to_string(),
        "laptop-mac is not a node; the nodes are altar, lab, oracle-1, oracle-2"
    );
}

#[tokio::test]
async fn what_each_node_lacks_is_told_when_none_answers() {
    let registry = registry("lab", &["oracle-1"]).await;
    let stores = [Store::Prometheus, Store::Loki];
    let refusal = choose(&registry, None, &stores).await.unwrap_err();
    let lacking = |node| format!("{node}'s prometheus does not answer and loki does not answer");
    assert_eq!(
        refusal.to_string(),
        format!(
            "no node can answer: {}; {}; oracle-1's prometheus is not ready (503 Service Unavailable); {}",
            lacking("lab"),
            lacking("altar"),
            lacking("oracle-2"),
        )
    );
}
