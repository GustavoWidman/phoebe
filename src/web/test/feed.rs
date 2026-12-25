//! what an open stream is sent as the fleet moves

use futures_util::{FutureExt, StreamExt};
use serde_json::Value;

use crate::web::{
    feed::{Feed, Frame},
    fixture::Fixture,
    wire::{HeartbeatState, Ms, Snapshot},
};

fn fleet() -> Snapshot {
    Snapshot::clone(&Fixture::new(0.0).feed().snapshot())
}

fn data(frame: &Frame) -> Value {
    serde_json::from_str(&frame.data).unwrap()
}

/// the heartbeat of the first service that has one
fn beat(snapshot: &mut Snapshot) -> &mut crate::web::wire::Heartbeat {
    let mut beats = snapshot.services.iter_mut().map(|s| &mut s.heartbeat);
    beats.find_map(Option::as_mut).unwrap()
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
async fn a_heartbeat_is_news_only_when_its_state_changes() {
    let feed = Feed::new(fleet());
    let mut events = Box::pin(feed.events());
    events.next().await.unwrap();

    let mut next = fleet();
    beat(&mut next).healthy_at = Some(Ms(1));
    feed.publish(next.clone());
    assert_eq!(events.next().await.unwrap().kind, "pulse");

    beat(&mut next).state = HeartbeatState::Late;
    feed.publish(next);
    assert_eq!(events.next().await.unwrap().kind, "change");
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
