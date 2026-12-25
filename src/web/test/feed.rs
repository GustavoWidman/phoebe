//! what an open stream is sent as the fleet moves

use futures_util::{FutureExt, StreamExt};
use serde_json::Value;

use crate::web::{
    feed::{Feed, Frame},
    fixture::Fixture,
    wire::{Ms, Snapshot},
};

fn fleet() -> Snapshot {
    Snapshot::clone(&Fixture::new(0.0).feed().snapshot())
}

fn data(frame: &Frame) -> Value {
    serde_json::from_str(&frame.data).unwrap()
}

#[tokio::test]
async fn a_browser_gets_the_fleet_then_only_what_differs() {
    let feed = Feed::new(fleet());
    let mut events = Box::pin(feed.events());
    let first = events.next().await.unwrap();
    assert_eq!(first.kind, "fleet");
    assert_eq!(data(&first)["kind"], "fleet");

    // the numbers move alone
    let mut next = fleet();
    next.pulse.at = Ms(next.pulse.at.0 + 15_000);
    feed.publish(next.clone());
    let pulse = events.next().await.unwrap();
    assert_eq!(pulse.kind, "pulse");
    assert_eq!(data(&pulse)["at"], next.pulse.at.0);

    // a machine and the alerts change, and nothing else is sent
    next.machines[0].hardware = None;
    next.alerts.clear();
    feed.publish(next.clone());
    let change = events.next().await.unwrap();
    assert_eq!(change.kind, "change");
    let change = data(&change);
    assert_eq!(change["machines"].as_array().unwrap().len(), 1);
    assert_eq!(change["machines"][0]["name"], next.machines[0].name.0);
    assert_eq!(change["services"], Value::Array(Vec::new()));
    assert_eq!(change["alerts"], Value::Array(Vec::new()));
    assert!(change.get("nodes").is_none());
    assert_eq!(events.next().await.unwrap().kind, "pulse");
    assert!(events.next().now_or_never().is_none());
}

#[tokio::test]
async fn a_page_left_open_hears_each_heartbeat() {
    let feed = Feed::new(fleet());
    let mut events = Box::pin(feed.events());
    events.next().await.unwrap();

    let mut next = fleet();
    let (name, beat) = next
        .services
        .iter_mut()
        .find_map(|service| Some((service.name.0.clone(), service.heartbeat.as_mut()?)))
        .unwrap();
    beat.healthy_at = Some(Ms(1_795_632_120_000));
    feed.publish(next);
    let change = data(&events.next().await.unwrap());
    let services = change["services"].as_array().unwrap();
    assert_eq!(services.len(), 1);
    assert_eq!(services[0]["name"], name);
    assert_eq!(
        services[0]["heartbeat"]["healthy_at"],
        1_795_632_120_000_i64
    );
}

#[tokio::test]
async fn a_browser_too_far_behind_starts_over_with_the_whole_fleet() {
    let feed = Feed::new(fleet());
    let mut slow = Box::pin(feed.events());
    slow.next().await.unwrap();
    let mut next = fleet();
    for cores in 1..200 {
        next.machines[0].hardware.as_mut().unwrap().cores = cores;
        feed.publish(next.clone());
    }

    let fresh = slow.next().await.unwrap();
    assert_eq!(fresh.kind, "fleet");
    assert_eq!(data(&fresh)["machines"][0]["hardware"]["cores"], 199);
    // and from there on it misses nothing
    next.machines[0].hardware = None;
    feed.publish(next);
    assert_eq!(slow.next().await.unwrap().kind, "change");
}
