// generated from src/web/wire.rs by `PHOEBE_BLESS=1 cargo test web::`; change the rust types, not this file

/** epoch milliseconds */
export type Ms = number;
/** a machine's name in the registry, nodes included */
export type Hostname = string & { readonly __host: unique symbol };
/** a service's name in the registry */
export type ServiceName = string & { readonly __service: unique symbol };
/** an alert's alertmanager fingerprint, 16 hex digits */
export type AlertId = string & { readonly __alert: unique symbol };

/** `GET /api/hello`, the one route that answers before signing in, and it carries no fleet data */
export type Hello = {
  /** the serving nodes' sign-in addresses, reachable only on the tailnet */
  signin: Array<string>;
  /** the web app build this server serves */
  build: string;
  schema: number;
};

/** what a browser sends to `POST /auth/session` to sign in: its public key, and its signature over `phoebe-signin-v1\n<public origin>\n<ts>` by the matching private key */
export type SignIn = {
  key: Jwk;
  ts: Ms;
  /** `r || s`, base64url, as WebCrypto signs */
  sig: string;
};

/** a P-256 public key as a JSON Web Key, as WebCrypto exports it */
export type Jwk = {
  kty: string;
  crv: string;
  x: string;
  y: string;
};

/** what signing in on the tailnet answers: the session to send as `Authorization: Phoebe <token>`, and who it is for */
export type SignedIn = {
  token: string;
  viewer: Viewer;
};

/** who is signed in, on which device, until when */
export type Viewer = {
  /** the tailnet login */
  login: string;
  /** the tailnet node, by its MagicDNS name */
  device: string;
  expires_at: Ms;
};

/** `GET /api/push`: the key a browser subscribes with, and the devices pushes go to, each the first 16 hex digits of its endpoint's SHA-256 */
export type PushView = {
  /** the VAPID public key, base64url, the browser's `applicationServerKey` */
  key: string;
  subscribed: Array<string>;
  /** the command that edits the subscription list */
  edit: string | null;
};

/** one message of `GET /api/stream`, whose event name is its `kind`. what rarely changes and what changes at every scrape travel apart */
export type StreamEvent =
  | { kind: "fleet" } & Snapshot
  | { kind: "change" } & Change
  | { kind: "pulse" } & Pulse
  | { kind: "expired" };

/** the fleet at one moment, as one node sees it */
export type Snapshot = {
  schema: number;
  /** the node whose phoebe built it, from whose view `nodes` is seen */
  served_by: Hostname;
  /** in registry order */
  nodes: Array<Node>;
  /** in registry order, nodes included */
  machines: Array<Machine>;
  /** by name, then by machine */
  services: Array<Service>;
  /** firing, newest first, then resolved in the last 24 hours, newest first */
  alerts: Array<Alert>;
  pulse: Pulse;
};

/** each machine and service replaces the one of its name (a service's is its machine's too); `nodes` and `alerts` replace the whole list */
export type Change = {
  nodes?: Array<Node>;
  machines: Array<Machine>;
  services: Array<Service>;
  alerts?: Array<Alert>;
};

/** what moves at every scrape */
export type Pulse = {
  /** the moment its numbers were read; it stands still while the serving node's prometheus does not answer */
  at: Ms;
  /** by machine name; a machine that does not answer is absent */
  machines: { [key in string]: Vitals };
  /** by `<machine>/<service>`: the median across nodes of the slowest of the service's probes, in milliseconds; absent while no node reaches it */
  latency: { [key in string]: number };
};

/** a node's stores, each up or not as `served_by` sees it */
export type Node = {
  name: Hostname;
  prometheus: boolean;
  loki: boolean;
  alertmanager: boolean;
  blackbox: boolean;
};

export type Machine = {
  name: Hostname;
  os: Os;
  /** a machine that is not always on rests instead of going down */
  always_on: boolean;
  /** as last scraped; unset until it first is */
  hardware: Hardware | null;
  state: MachineState;
};

export type Os = "nixos" | "darwin";

export type Hardware = {
  /** `aarch64`, `x86_64` */
  arch: string;
  cores: number;
  mem_bytes: number;
  /** the size of the root filesystem */
  disk_bytes: number;
};

/** whether the machine answers its scrapes. a `since` is absent while it is not known; once known it stays as it is for as long as the state holds. while the serving node's prometheus does not answer, a machine keeps the state it was last seen in */
export type MachineState =
  | {
      kind: "up";
      since?: Ms;
      /** absent while it was not measured */
      booted_at?: Ms;
      /** absent while they were not measured */
      units?: Units;
      /** `/` first, then by mount */
      volumes: Array<Volume>;
    }
  | { kind: "down"; since?: Ms }
  | { kind: "resting"; since?: Ms };

/** a filesystem that is really there and stays: no memory, network, boot or recovery ones, and one entry for all that share a disk's space */
export type Volume = {
  /** where it is mounted */
  mount: string;
  bytes: number;
  /** the fraction in use, to 3 decimals */
  used: number;
};

/** the machine's last scrape. each number is absent while it is not known, which is not the same as zero */
export type Vitals = {
  /** the fraction of cpu time spent working, over the last minute */
  cpu?: number;
  /** the fraction of memory in use */
  mem?: number;
  /** the fraction of the root filesystem in use */
  disk?: number;
  /** the fraction of swap in use; absent on a machine without swap */
  swap?: number;
  /** the 1-minute load average */
  load1?: number;
  /** bytes per second received */
  rx?: number;
  /** bytes per second sent */
  tx?: number;
  /** bytes per second read from its disks */
  read?: number;
  /** bytes per second written to its disks */
  write?: number;
  /** degrees Celsius of its hottest sensor; absent on a machine without one */
  temp?: number;
};

/** the machine's systemd units, or its launchd jobs on darwin */
export type Units = {
  active: number;
  failed: Array<FailedUnit>;
};

export type FailedUnit = {
  name: string;
  /** absent while it is not known */
  since?: Ms;
};

/** a service in the registry. two machines may each run a service of one name, so a service is its name and its machine together; services sort by name, then by machine */
export type ServiceId = {
  name: ServiceName;
  machine: Hostname;
};

export type Service = {
  name: ServiceName;
  machine: Hostname;
  /** unset for a service with no unit of its own */
  unit: UnitStatus | null;
  /** in registry order */
  probes: Array<Probe>;
  /** unset for a service that reports no heartbeat */
  heartbeat: Heartbeat | null;
};

export type UnitStatus = {
  /** the systemd unit, or the launchd label on darwin */
  name: string;
  state: UnitState;
  /** when it entered `state`; absent while it is not known */
  since?: Ms;
};

export type UnitState = "active" | "activating" | "inactive" | "failed" | "unknown";

/** a gauge on the service's machine, holding when the service last knew itself healthy */
export type Heartbeat = {
  metric: string;
  /** how far behind the gauge may fall before ServiceStale fires */
  within_ms: number;
  state: HeartbeatState;
  /** the last moment the service knew itself healthy; unset while the gauge is missing. it moves all the time, so no change is sent for it alone: it is as of the last event that carried the service */
  healthy_at: Ms | null;
};

export type HeartbeatState = "fresh" | "late" | "missing" | "unknown";

/** one probe of a service, as every node that answered runs it */
export type Probe = {
  kind: ProbeKind;
  /** a URL for http, `host:port` for the others, a server for dns */
  target: string;
  /** whether it speaks TLS from the first byte, as an https URL does */
  tls: boolean;
  /** the earliest expiry in the certificate chain it was served */
  cert_expires_at: Ms | null;
  /** one per node that answered, in registry order */
  views: Array<ProbeView>;
};

export type ProbeKind = "http" | "tcp" | "smtp" | "imap" | "dns";

/** the last probe one node ran */
export type ProbeView = {
  node: Hostname;
  ok: boolean;
  /** when `ok` last changed; absent while it is not known */
  since?: Ms;
};

export type Alert = {
  id: AlertId;
  /** the rule's alertname */
  rule: string;
  severity: Severity;
  state: AlertState;
  /** when the first node fired it */
  starts_at: Ms;
  machine: Hostname | null;
  /** the registry service it is about, from its `service` and `machine` labels */
  service: ServiceId | null;
  summary: string;
  /** the nodes whose prometheus fires it, or fired it once it resolved; a node that did not answer is left out */
  seen_by: Array<Hostname>;
  labels: { [key in string]: string };
};

export type Severity = "page" | "info";

export type AlertState = { kind: "firing" } | { kind: "resolved"; at: Ms };

/** `GET /api/alerts/<id>` */
export type AlertDetail = {
  alert: Alert;
  /** oldest first */
  timeline: Array<TimelineEntry>;
  /** the one chart that shows what fired it, around when it did */
  chart: Charts | null;
};

export type TimelineEntry =
  | { kind: "pending"; at: Ms; node: Hostname }
  | { kind: "firing"; at: Ms; node: Hostname }
  | { kind: "resolved"; at: Ms; node: Hostname }
  | { kind: "notified"; at: Ms; by: Hostname; resolved: boolean };

/** `GET /api/trends`: the last 24 hours in 48 buckets of 30 minutes, oldest first, for sparklines and uptime bars. buckets start on the half hour, so a moment stays in its bucket; the last one is still filling. null where nothing was measured */
export type Trends = {
  /** when the first bucket starts */
  from: Ms;
  step_ms: number;
  /** in registry order */
  machines: Array<MachineTrend>;
  /** by name, then by machine */
  services: Array<ServiceTrend>;
};

export type MachineTrend = {
  name: Hostname;
  /** the fraction of its scrapes it answered */
  up: Array<number | null>;
  cpu: Array<number | null>;
  mem: Array<number | null>;
  /** bytes per second, received and sent together */
  net: Array<number | null>;
};

export type ServiceTrend = {
  name: ServiceName;
  machine: Hostname;
  /** the fraction of its probes' runs, over every node, that succeeded; for a service without probes, the fraction of the time its unit was active */
  up: Array<number | null>;
  /** milliseconds, the median across the nodes that reach it */
  latency: Array<number | null>;
};

/** `GET /api/charts`: every chart of one subject over a range, all on one grid of `points` points */
export type Charts = {
  of: Subject;
  /** the first point. every point is a whole number of steps since the epoch, so answers within one step share their grid */
  from: Ms;
  step_ms: number;
  points: number;
  /** a chart the subject has nothing for is left out */
  charts: Array<Chart>;
};

export type Subject = "fleet" | { machine: Hostname } | { service: ServiceId };

export type Chart = {
  metric: Metric;
  lines: Array<Line>;
};

/** `cpu`, `mem`, `swap` and `disk` are fractions, `load` the 1-minute load average, `net` and `io` bytes per second, `temp` degrees Celsius, and `latency` milliseconds, the slowest of a service's probes */
export type Metric =
  | "cpu"
  | "mem"
  | "swap"
  | "disk"
  | "load"
  | "net"
  | "io"
  | "temp"
  | "latency";

export type Line = {
  /** the metric, `rx` or `tx` for a machine's `net`, `read` or `write` for its `io`, the node a latency is from, or the machine in the fleet's charts */
  name: string;
  /** one per point, each over the step that ends there; null where nothing was measured */
  values: Array<number | null>;
  /** for a latency, the spans a probe failed for a minute or more, as against the nulls where nothing was measured at all; absent when none did */
  failing?: Array<[Ms, Ms]>;
};

/** `GET /api/logs` */
export type LogPage = {
  /** newest first; lines of one moment from one unit keep the order they were written in */
  lines: Array<LogLine>;
  /** passed back as `before`, the next page's older lines; absent when nothing older is left */
  before?: string;
  /** how far back this page looked. a search over a long time stops after about 1.5 seconds with what it has, and `before` carries on from there */
  searched_to: Ms;
};

export type LogLine = {
  /** unique, and the same line has the same id in every answer */
  id: string;
  at: Ms;
  machine: Hostname;
  /** the unit that wrote it, or the log file on darwin */
  unit: string;
  level: Level;
  /** the message alone, without the time and level the program wrote before it; the line as it was written where `raw` asks for that */
  text: string;
  /** what the program logged beside the message, by name, in its order; absent when there is nothing */
  fields?: Array<[string, string]>;
  /** true when it carries on the line its unit wrote before it: a stack trace, a wrapped message; absent otherwise */
  more?: boolean;
};

/** the most severe first */
export type Level = "error" | "warn" | "info" | "debug";

/** one message of `GET /api/logs/tail` */
export type LogEvent = { kind: "lines"; lines: Array<LogLine> } | { kind: "expired" };

/** `GET /api/logs/around`: a line and those its unit wrote around it, each list newest first */
export type LogContext = {
  newer: Array<LogLine>;
  line: LogLine;
  older: Array<LogLine>;
};

/** `GET /api/logs/volume`: how many lines each step holds, by level, the first step beginning at `from` */
export type LogVolume = {
  from: Ms;
  step_ms: number;
  error: Array<number>;
  warn: Array<number>;
  /** info and debug */
  other: Array<number>;
};

/** one of `GET /api/logs/sources`: a unit that wrote within the last 24 hours. they come by machine, then the one with the most lines first */
export type LogSource = {
  machine: Hostname;
  /** as a line's `unit` */
  unit: string;
  /** the registry service whose unit it is */
  service: ServiceName | null;
  lines: number;
  errors: number;
};

/** what `POST /fixture/seek` answers: where the simulated fleet's clock is */
export type FixtureClock = {
  /** seconds after the timeline starts */
  t: number;
  /** timeline seconds per real second; 0 holds the clock */
  speed: number;
  /** the moment it is in the simulated fleet */
  now: Ms;
};
