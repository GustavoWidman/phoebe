//! the fleet as every open stream shows it. each snapshot published becomes
//! what differs from the one before and the numbers that move, serialized
//! once and sent to every browser. a browser gets the whole fleet when it
//! connects, and again if it falls too far behind to be sent every change,
//! so what it holds is always what was published

use std::sync::{Arc, Mutex};

use futures_util::Stream;
use tokio::sync::broadcast;

use super::wire::{Change, HeartbeatState, Service, Snapshot, StreamEvent};

/// how many events a browser may fall behind before it is sent the whole
/// fleet again: about eight minutes of them
const BEHIND: usize = 64;

/// one event, ready to send
#[derive(Clone, Debug)]
pub struct Frame {
    pub kind: &'static str,
    pub data: Arc<str>,
}

impl Frame {
    pub fn of(event: &StreamEvent) -> Self {
        Self {
            kind: match event {
                StreamEvent::Fleet(_) => "fleet",
                StreamEvent::Change(_) => "change",
                StreamEvent::Pulse(_) => "pulse",
                StreamEvent::Expired => "expired",
            },
            data: serde_json::to_string(event)
                .expect("wire types always serialize")
                .into(),
        }
    }
}

pub struct Feed {
    published: Mutex<Published>,
    /// sent to with `published` locked, so whoever subscribes with it locked
    /// gets exactly the events after the snapshot it holds
    events: broadcast::Sender<Frame>,
}

struct Published {
    snapshot: Arc<Snapshot>,
    /// `snapshot` as an event, made for the first browser that needs it
    fleet: Option<Frame>,
}

impl Feed {
    pub fn new(snapshot: Snapshot) -> Arc<Self> {
        Arc::new(Self {
            published: Mutex::new(Published {
                snapshot: Arc::new(snapshot),
                fleet: None,
            }),
            events: broadcast::Sender::new(BEHIND),
        })
    }

    /// what was last published
    #[cfg(test)]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.published.lock().unwrap().snapshot.clone()
    }

    /// sends every browser what `snapshot` changes, if anything, and its pulse
    pub fn publish(&self, snapshot: Snapshot) {
        let mut published = self.published.lock().unwrap();
        // no receiver is no error: the next browser gets the whole fleet
        if let Some(change) = change(&published.snapshot, &snapshot) {
            let _ = self.events.send(Frame::of(&StreamEvent::Change(change)));
        }
        let pulse = StreamEvent::Pulse(snapshot.pulse.clone());
        let _ = self.events.send(Frame::of(&pulse));
        *published = Published {
            snapshot: Arc::new(snapshot),
            fleet: None,
        };
    }

    fn join(&self) -> (Frame, broadcast::Receiver<Frame>) {
        let mut published = self.published.lock().unwrap();
        let events = self.events.subscribe();
        let Published { snapshot, fleet } = &mut *published;
        let fleet = fleet
            .get_or_insert_with(|| Frame::of(&StreamEvent::Fleet(Snapshot::clone(snapshot))))
            .clone();
        (fleet, events)
    }

    /// the whole fleet, then every event published after it
    pub fn events(self: &Arc<Self>) -> impl Stream<Item = Frame> + Send + use<> {
        futures_util::stream::unfold(
            (self.clone(), None::<broadcast::Receiver<Frame>>),
            |(feed, mut events)| async move {
                loop {
                    let Some(joined) = &mut events else {
                        let (fleet, joined) = feed.join();
                        return Some((fleet, (feed, Some(joined))));
                    };
                    match joined.recv().await {
                        Ok(frame) => return Some((frame, (feed, events))),
                        Err(broadcast::error::RecvError::Lagged(_)) => events = None,
                        Err(broadcast::error::RecvError::Closed) => return None,
                    }
                }
            },
        )
    }
}

/// what of `next` differs from `last`, unless nothing does
fn change(last: &Snapshot, next: &Snapshot) -> Option<Change> {
    let change = Change {
        nodes: (last.nodes != next.nodes).then(|| next.nodes.clone()),
        machines: next
            .machines
            .iter()
            .filter(|machine| !last.machines.contains(machine))
            .cloned()
            .collect(),
        services: next
            .services
            .iter()
            .filter(|service| !last.services.iter().any(|last| same(last, service)))
            .cloned()
            .collect(),
        alerts: (last.alerts != next.alerts).then(|| next.alerts.clone()),
    };
    (change != Change::default()).then_some(change)
}

/// whether two services are one in every way but the moment it was healthy,
/// which moves all the time
fn same(last: &Service, next: &Service) -> bool {
    let beat = |service: &Service| -> Option<(String, i64, HeartbeatState)> {
        let beat = service.heartbeat.as_ref()?;
        Some((beat.metric.clone(), beat.within_ms, beat.state))
    };
    last.name == next.name
        && last.machine == next.machine
        && last.unit == next.unit
        && last.probes == next.probes
        && beat(last) == beat(next)
}
