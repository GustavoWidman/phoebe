//! what the web app reads, as the server serializes it. the browser's
//! types in `web/src/lib/wire/types.ts` and the examples in
//! `contract/web.json` are generated from these, so a change here is a
//! change to the contract.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// the version of these shapes; raised only when a change would break a
/// browser still running the previous build
pub const SCHEMA: u16 = 3;

/// epoch milliseconds
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ms(pub i64);

impl Ms {
    pub fn now() -> Self {
        Self(super::live::now())
    }
}

macro_rules! name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl From<&str> for $name {
            fn from(name: &str) -> Self {
                Self(name.to_owned())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

name!(
    /// a machine's name in the registry, nodes included
    Hostname
);
name!(
    /// a service's name in the registry, unique on its machine
    ServiceName
);
name!(
    /// one firing of an alert: its alertmanager fingerprint, 16 hex digits,
    /// and the second it began, as `<fingerprint>-<epoch seconds>`. the
    /// fingerprint alone names the latest firing
    AlertId
);
name!(
    /// an alert's alertmanager fingerprint, the same every time it fires
    Fingerprint
);

impl Fingerprint {
    /// what alertmanager makes of an alert's labels: FNV-1a over the sorted
    /// names and values, each followed by 0xff
    pub fn of(labels: &BTreeMap<String, String>) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for text in labels.iter().flat_map(|(name, value)| [name, value]) {
            for byte in text.bytes().chain([0xff]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        Self(format!("{hash:016x}"))
    }
}

impl AlertId {
    pub fn new(alert: &Fingerprint, starts_at: Ms) -> Self {
        Self(format!("{alert}-{}", starts_at.0.div_euclid(1_000)))
    }

    /// the alert, and when the firing began, in seconds, if it names one
    fn parts(&self) -> (&str, Option<i64>) {
        match self.0.split_once('-') {
            Some((alert, began)) => (alert, began.parse().ok()),
            None => (&self.0, None),
        }
    }

    pub fn alert(&self) -> Fingerprint {
        Fingerprint::from(self.parts().0)
    }

    /// the firing it names among `alerts`: the one that began closest to
    /// when it says, as a node that answers late can move that by seconds
    pub fn find(&self, alerts: Vec<Alert>) -> Option<Alert> {
        let (alert, began) = self.parts();
        let same = alerts
            .into_iter()
            .filter(|other| other.id.parts().0 == alert);
        match began {
            Some(began) => same.min_by_key(|other| (other.starts_at.0 / 1_000).abs_diff(began)),
            None => same.max_by_key(|other| other.starts_at),
        }
    }
}

/// a service in the registry. two machines may each run a service of one
/// name, so a service is its name and its machine together; services sort
/// by name, then by machine
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ServiceId {
    pub name: ServiceName,
    pub machine: Hostname,
}

impl ServiceId {
    pub fn new(machine: &str, name: &str) -> Self {
        Self {
            name: ServiceName::from(name),
            machine: Hostname::from(machine),
        }
    }

    /// `<machine>/<name>`, as a browser names a service: a machine's name
    /// holds no `/`, so the first one ends it
    pub fn parse(path: &str) -> Option<Self> {
        let (machine, name) = path.split_once('/')?;
        (!machine.is_empty() && !name.is_empty()).then(|| Self::new(machine, name))
    }

    /// what [ServiceId::parse] reads back
    pub fn path(&self) -> String {
        format!("{}/{}", self.machine, self.name)
    }
}

impl std::fmt::Display for ServiceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on {}", self.name, self.machine)
    }
}

/// `GET /api/hello`, the one route that answers before signing in, and it
/// carries no fleet data
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Hello {
    /// the serving nodes' sign-in addresses, reachable only on the tailnet
    pub signin: Vec<String>,
    /// the web app build this server serves
    pub build: String,
    pub schema: u16,
}

/// what a browser sends to `POST /auth/session` to sign in: its public
/// key, and its signature over `phoebe-signin-v1\n<public origin>\n<ts>` by
/// the matching private key
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SignIn {
    pub key: Jwk,
    pub ts: Ms,
    /// `r || s`, base64url, as WebCrypto signs
    pub sig: String,
}

/// a P-256 public key as a JSON Web Key, as WebCrypto exports it
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Jwk {
    pub kty: String,
    pub crv: String,
    pub x: String,
    pub y: String,
}

/// what signing in on the tailnet answers: the session to send as
/// `Authorization: Phoebe <token>`, and who it is for
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SignedIn {
    pub token: String,
    pub viewer: Viewer,
}

/// who is signed in, on which device, until when
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Viewer {
    /// the tailnet login
    pub login: String,
    /// the tailnet node, by its MagicDNS name
    pub device: String,
    pub expires_at: Ms,
}

/// `GET /api/push`: the key a browser subscribes with, and the devices
/// pushes go to, each the first 16 hex digits of its endpoint's SHA-256
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct PushView {
    /// the VAPID public key, base64url, the browser's `applicationServerKey`
    pub key: String,
    pub subscribed: Vec<String>,
    /// the command that edits the subscription list
    pub edit: Option<String>,
}

/// one message of `GET /api/stream`, whose event name is its `kind`. what
/// rarely changes and what changes at every scrape travel apart
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StreamEvent {
    /// the whole fleet: sent on connect, and again to a browser that fell
    /// too far behind to be sent every change
    Fleet(Snapshot),
    /// what differs from the event before it, never empty
    Change(Change),
    /// the numbers of one scrape, sent every 15 seconds even when nothing
    /// else changed, so a browser knows how fresh its view is
    Pulse(Pulse),
    /// the session ended; the stream closes after this
    Expired,
}

/// the fleet at one moment, as one node sees it
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Snapshot {
    pub schema: u16,
    /// the node whose phoebe built it, from whose view `nodes` is seen
    pub served_by: Hostname,
    /// in registry order
    pub nodes: Vec<Node>,
    /// in registry order, nodes included
    pub machines: Vec<Machine>,
    /// by name, then by machine
    pub services: Vec<Service>,
    /// firing, newest first, then resolved in the last 24 hours, newest first
    pub alerts: Vec<Alert>,
    pub pulse: Pulse,
}

/// each machine and service replaces the one of its name (a service's is
/// its machine's too); `nodes` and `alerts` replace the whole list
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Change {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub nodes: Option<Vec<Node>>,
    pub machines: Vec<Machine>,
    pub services: Vec<Service>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub alerts: Option<Vec<Alert>>,
}

/// what moves at every scrape
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Pulse {
    /// the moment its numbers were read; it stands still while the serving
    /// node's prometheus does not answer
    pub at: Ms,
    /// by machine name; a machine that does not answer is absent
    pub machines: BTreeMap<String, Vitals>,
    /// by `<machine>/<service>`: the median across nodes of the slowest of
    /// the service's probes, in milliseconds; absent while no node reaches it
    pub latency: BTreeMap<String, f64>,
}

/// a node's stores, each up or not as `served_by` sees it
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Node {
    pub name: Hostname,
    pub prometheus: bool,
    pub loki: bool,
    pub alertmanager: bool,
    pub blackbox: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Machine {
    pub name: Hostname,
    pub os: Os,
    /// a machine that is not always on rests instead of going down
    pub always_on: bool,
    /// as last scraped; unset until it first is
    pub hardware: Option<Hardware>,
    pub state: MachineState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Os {
    NixOs,
    Darwin,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Hardware {
    /// `aarch64`, `x86_64`
    pub arch: String,
    pub cores: u32,
    pub mem_bytes: u64,
    /// the size of the root filesystem
    pub disk_bytes: u64,
}

/// whether the machine answers its scrapes. a `since` is absent while it is
/// not known; once known it stays as it is for as long as the state holds.
/// while the serving node's prometheus does not answer, a machine keeps the
/// state it was last seen in
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MachineState {
    /// answering since `since`
    Up {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        since: Option<Ms>,
        /// absent while it was not measured
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        booted_at: Option<Ms>,
        /// absent while they were not measured
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        units: Option<Units>,
        /// `/` first, then by mount
        volumes: Vec<Volume>,
    },
    /// an always-on machine that stopped answering at `since`
    Down {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        since: Option<Ms>,
    },
    /// a machine that is not always on, asleep or off since `since`; never
    /// an alert
    Resting {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        since: Option<Ms>,
    },
}

/// a filesystem that is really there and stays: no memory, network, boot or
/// recovery ones, and one entry for all that share a disk's space
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Volume {
    /// where it is mounted
    pub mount: String,
    pub bytes: u64,
    /// the fraction in use, to 3 decimals
    pub used: f64,
}

/// the machine's last scrape. each number is absent while it is not known,
/// which is not the same as zero
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Vitals {
    /// the fraction of cpu time spent working, over the last minute
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub cpu: Option<f64>,
    /// the fraction of memory in use
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub mem: Option<f64>,
    /// the fraction of the root filesystem in use
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub disk: Option<f64>,
    /// the fraction of swap in use; absent on a machine without swap
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub swap: Option<f64>,
    /// the 1-minute load average
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub load1: Option<f64>,
    /// bytes per second received
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub rx: Option<f64>,
    /// bytes per second sent
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub tx: Option<f64>,
    /// bytes per second read from its disks
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub read: Option<f64>,
    /// bytes per second written to its disks
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub write: Option<f64>,
    /// degrees Celsius of its hottest sensor; absent on a machine without one
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub temp: Option<f64>,
}

/// the machine's systemd units, or its launchd jobs on darwin
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Units {
    pub active: u32,
    pub failed: Vec<FailedUnit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FailedUnit {
    pub name: String,
    /// absent while it is not known
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub since: Option<Ms>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Service {
    pub name: ServiceName,
    pub machine: Hostname,
    /// unset for a service with no unit of its own
    pub unit: Option<UnitStatus>,
    /// in registry order
    pub probes: Vec<Probe>,
    /// unset for a service that reports no heartbeat
    pub heartbeat: Option<Heartbeat>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct UnitStatus {
    /// the systemd unit, or the launchd label on darwin
    pub name: String,
    pub state: UnitState,
    /// when it entered `state`; absent while it is not known
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub since: Option<Ms>,
    /// the systemd timer of its own name, which makes it a job: inactive
    /// between two runs. absent for a unit without one
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub timer: Option<Timer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Timer {
    /// whether it will start its unit again, which a stopped one does not
    pub active: bool,
    /// when it last started its unit; absent if it never did
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub ran_at: Option<Ms>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UnitState {
    Active,
    /// starting, or restarting after it exited
    Activating,
    Inactive,
    Failed,
    /// its machine is not answering, or its state was not measured
    Unknown,
}

/// a gauge on the service's machine, holding when the service last knew
/// itself healthy
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Heartbeat {
    pub metric: String,
    /// how far behind the gauge may fall before ServiceStale fires
    pub within_ms: i64,
    pub state: HeartbeatState,
    /// the last moment the service knew itself healthy; unset while the
    /// gauge is missing
    pub healthy_at: Option<Ms>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HeartbeatState {
    /// healthy within `within_ms`
    Fresh,
    /// last healthy longer ago than `within_ms`
    Late,
    /// its machine answers, without the gauge
    Missing,
    /// its machine is not answering
    Unknown,
}

/// one probe of a service, as every node that answered runs it
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Probe {
    pub kind: ProbeKind,
    /// a URL for http, `host:port` for the others, a server for dns
    pub target: String,
    /// whether it speaks TLS from the first byte, as an https URL does
    pub tls: bool,
    /// the earliest expiry in the certificate chain it was served
    pub cert_expires_at: Option<Ms>,
    /// one per node that answered, in registry order
    pub views: Vec<ProbeView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ProbeKind {
    Http,
    Tcp,
    Smtp,
    Imap,
    Dns,
}

/// the last probe one node ran
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ProbeView {
    pub node: Hostname,
    pub ok: bool,
    /// when `ok` last changed; absent while it is not known
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub since: Option<Ms>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Alert {
    pub id: AlertId,
    /// the rule's alertname
    pub rule: String,
    pub severity: Severity,
    pub state: AlertState,
    /// when the first node fired it
    pub starts_at: Ms,
    pub machine: Option<Hostname>,
    /// the registry service it is about, from its `service` and `machine`
    /// labels
    pub service: Option<ServiceId>,
    pub summary: String,
    /// the nodes whose prometheus fires it, or fired it if it resolved; a
    /// node that does not answer is left out
    pub seen_by: Vec<Hostname>,
    pub labels: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// pushed to the phone
    Page,
    /// shown in the app only
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AlertState {
    Firing,
    /// no node fires it since `at`
    Resolved {
        at: Ms,
    },
}

/// `GET /api/alerts/<id>`
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct AlertDetail {
    pub alert: Alert,
    /// oldest first
    pub timeline: Vec<TimelineEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimelineEntry {
    /// the rule's condition held on `node`, which waits out its duration
    Pending {
        at: Ms,
        node: Hostname,
    },
    Firing {
        at: Ms,
        node: Hostname,
    },
    Resolved {
        at: Ms,
        node: Hostname,
    },
    /// the phoebe on `by` pushed the alert, or its resolution
    Notified {
        at: Ms,
        by: Hostname,
        resolved: bool,
    },
}

/// `GET /api/trends`: every machine's measures and every service's checks
/// over a range, all on one grid of `points` points. a point stands for the
/// step that ends there, and is null where nothing was measured
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Trends {
    /// the first point. every point is a whole number of steps since the
    /// epoch, so answers with one step share their points
    pub from: Ms,
    pub step_ms: i64,
    pub points: u32,
    /// in registry order
    pub machines: Vec<MachineTrend>,
    /// by name, then by machine
    pub services: Vec<ServiceTrend>,
}

/// each measure as [Vitals] has it
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MachineTrend {
    pub name: Hostname,
    /// the fraction of its scrapes it answered
    pub up: Vec<Option<f64>>,
    pub cpu: Vec<Option<f64>>,
    pub mem: Vec<Option<f64>>,
    pub disk: Vec<Option<f64>>,
    pub swap: Vec<Option<f64>>,
    pub load: Vec<Option<f64>>,
    pub temp: Vec<Option<f64>>,
    pub rx: Vec<Option<f64>>,
    pub tx: Vec<Option<f64>>,
    pub read: Vec<Option<f64>>,
    pub write: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ServiceTrend {
    pub name: ServiceName,
    pub machine: Hostname,
    /// the fraction of its probes' runs, over every node, that succeeded;
    /// for a service without probes, the fraction of the time its heartbeat
    /// was on time, or that its unit was active where it has none. a job on a
    /// timer has a unit that had not failed, and a timer that was active
    pub up: Vec<Option<f64>>,
    /// milliseconds, the median across the nodes that reach it
    pub latency: Vec<Option<f64>>,
}

/// `GET /api/latency`: how long each node's probes of one service took over
/// a range, on the grid [Trends] has for it
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Latency {
    pub from: Ms,
    pub step_ms: i64,
    pub points: u32,
    /// every node that probes, in registry order; none for a service
    /// without probes
    pub nodes: Vec<NodeLatency>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct NodeLatency {
    pub node: Hostname,
    /// milliseconds the slowest probe took; null where one failed or
    /// nothing was measured
    pub values: Vec<Option<f64>>,
    /// the spans a probe failed for a minute or more, as against those where
    /// nothing was measured
    pub failing: Vec<(Ms, Ms)>,
}

/// `GET /api/logs`
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LogPage {
    /// newest first; lines of one moment from one unit keep the order they
    /// were written in
    pub lines: Vec<LogLine>,
    /// passed back as `before`, the next page's older lines; absent when
    /// nothing older is left
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub before: Option<String>,
    /// how far this page looked: back, or ahead with `order=oldest`, which is
    /// past now once nothing newer is left. a search over a long time stops
    /// after about 1.5 seconds with what it has. `before` carries on from
    /// there, and going ahead a `from` of this moment
    pub searched_to: Ms,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LogLine {
    /// unique, and the same line has the same id in every answer
    pub id: String,
    pub at: Ms,
    pub machine: Hostname,
    /// the unit that wrote it, or the log file on darwin
    pub unit: String,
    pub level: Level,
    /// the message alone, without the time and level the program wrote
    /// before it
    pub text: String,
    /// what the program logged beside the message, by name, in its order;
    /// absent when there is nothing
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<(String, String)>>"))]
    pub fields: Vec<(String, String)>,
    /// true when it carries on the line its unit wrote before it: a stack
    /// trace, a wrapped message; absent otherwise
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub more: bool,
}

/// the most severe first
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, clap::ValueEnum,
)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

/// one message of `GET /api/logs/tail`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LogEvent {
    /// lines that arrived since the last, oldest first
    Lines { lines: Vec<LogLine> },
    /// the session ended; the stream closes after this
    Expired,
}

/// `GET /api/logs/around`: a line and those its unit wrote around it, each
/// list newest first
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LogContext {
    pub newer: Vec<LogLine>,
    pub line: LogLine,
    pub older: Vec<LogLine>,
}

/// `GET /api/logs/volume`: how many lines each step holds, by level, the
/// first step beginning at `from`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LogVolume {
    pub from: Ms,
    pub step_ms: i64,
    pub error: Vec<u32>,
    pub warn: Vec<u32>,
    /// info and debug
    pub other: Vec<u32>,
}

/// one of `GET /api/logs/sources`: a unit that wrote within the last 24
/// hours. they come by machine, then the one with the most lines first
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LogSource {
    pub machine: Hostname,
    /// as a line's `unit`
    pub unit: String,
    /// the registry service whose unit it is
    pub service: Option<ServiceName>,
    pub lines: u64,
    pub errors: u64,
}

/// what `POST /fixture/seek` answers: where the simulated fleet's clock is
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FixtureClock {
    /// seconds after the timeline starts
    pub t: f64,
    /// timeline seconds per real second; 0 holds the clock
    pub speed: f64,
    /// the moment it is in the simulated fleet
    pub now: Ms,
}
