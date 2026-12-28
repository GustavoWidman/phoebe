/**
 * Every answer the server sends, checked against the types it declares. Everything past here
 * trusts its types. A field the app does not know is dropped, so a newer server may add fields.
 */
import type {
	Alert,
	AlertDetail,
	AlertId,
	Change,
	FailedUnit,
	Hardware,
	Heartbeat,
	Hello,
	Hostname,
	Latency,
	Level,
	LogContext,
	LogEvent,
	LogLine,
	LogPage,
	LogSource,
	LogVolume,
	Machine,
	MachineState,
	MachineTrend,
	Ms,
	Node,
	NodeLatency,
	Probe,
	ProbeView,
	Pulse,
	PushView,
	Service,
	ServiceId,
	ServiceName,
	ServiceTrend,
	SignedIn,
	Snapshot,
	StreamEvent,
	TimelineEntry,
	Timer,
	Trends,
	UnitStatus,
	Units,
	Viewer,
	Vitals,
	Volume
} from './model.ts';

/** the version of the shapes this build reads; a server of another serves another build */
export const SCHEMA = 3;

export class ParseError extends Error {}

export type Parser<T> = (value: unknown, at: string) => T;

const fail = (at: string, want: string): never => {
	throw new ParseError(`${at}: not ${want}`);
};

const str: Parser<string> = (v, at) => (typeof v === 'string' ? v : fail(at, 'a string'));
export const num: Parser<number> = (v, at) =>
	typeof v === 'number' && Number.isFinite(v) ? v : fail(at, 'a number');
const bool: Parser<boolean> = (v, at) => (typeof v === 'boolean' ? v : fail(at, 'true or false'));
const ms = num as Parser<Ms>;
const host = str as Parser<Hostname>;
const service = str as Parser<ServiceName>;
const alertId = str as Parser<AlertId>;

/** a field left out where there is nothing to say, as null */
const absent =
	<T>(p: Parser<T>): Parser<T | null> =>
	(v, at) =>
		v == null ? null : p(v, at);

/** a field left out where there is nothing to say */
const optional =
	<T>(p: Parser<T>): Parser<T | undefined> =>
	(v, at) =>
		v == null ? undefined : p(v, at);

const list =
	<T>(p: Parser<T>): Parser<T[]> =>
	(v, at) =>
		Array.isArray(v) ? v.map((x, i) => p(x, `${at}[${i}]`)) : fail(at, 'a list');

/** a list left out where it is empty */
const some =
	<T>(p: Parser<T>): Parser<T[]> =>
	(v, at) =>
		v == null ? [] : list(p)(v, at);

const oneOf =
	<T extends string>(...values: T[]): Parser<T> =>
	(v, at) =>
		values.includes(v as T) ? (v as T) : fail(at, values.join(' or '));

const record = (v: unknown, at: string) =>
	typeof v === 'object' && v !== null && !Array.isArray(v)
		? (v as Record<string, unknown>)
		: fail(at, 'an object');

function obj<T>(shape: { [K in keyof T]-?: Parser<T[K]> }): Parser<T> {
	return (v, at) => {
		const r = record(v, at);
		const out = {} as T;
		for (const k in shape) {
			const value = shape[k](r[k], `${at}.${k}`);
			if (value !== undefined) out[k] = value;
		}
		return out;
	};
}

type Cases<T extends { kind: string }> = {
	[K in T['kind']]: Parser<Omit<Extract<T, { kind: K }>, 'kind'>>;
};

function tagged<T extends { kind: string }>(cases: Cases<T>): Parser<T> {
	return (v, at) => {
		const kind = record(v, at).kind as T['kind'];
		if (typeof kind !== 'string' || !Object.hasOwn(cases, kind))
			fail(`${at}.kind`, Object.keys(cases).join(' or '));
		return { kind, ...cases[kind](v, at) } as unknown as T;
	};
}

const none: Parser<Record<never, never>> = (v, at) => (record(v, at), {});

const byName =
	<T>(p: Parser<T>): Parser<{ [key in string]: T }> =>
	(v, at) => {
		const r = record(v, at);
		const out: Record<string, T> = {};
		for (const k in r) out[k] = p(r[k], `${at}.${k}`);
		return out;
	};

/** a tuple whose every slot has its own parser */
const tuple =
	<T extends unknown[]>(...ps: { [K in keyof T]: Parser<T[K]> }): Parser<T> =>
	(v, at) =>
		Array.isArray(v) && v.length === ps.length
			? (ps.map((p, i) => p(v[i], `${at}[${i}]`)) as T)
			: fail(at, `a list of ${ps.length}`);

const node = obj<Node>({
	name: host,
	prometheus: bool,
	loki: bool,
	alertmanager: bool,
	blackbox: bool
});

const since = absent(ms);

const machineState = tagged<MachineState>({
	up: obj({
		since,
		booted_at: absent(ms),
		units: absent(obj<Units>({ active: num, failed: list(obj<FailedUnit>({ name: str, since })) })),
		volumes: list(obj<Volume>({ mount: str, bytes: num, used: num }))
	}),
	down: obj({ since }),
	resting: obj({ since })
});

const machine = obj<Machine>({
	name: host,
	os: oneOf('nixos', 'darwin'),
	always_on: bool,
	hardware: absent(obj<Hardware>({ arch: str, cores: num, mem_bytes: num, disk_bytes: num })),
	state: machineState
});

const probe = obj<Probe>({
	kind: oneOf('http', 'tcp', 'smtp', 'imap', 'dns'),
	target: str,
	tls: bool,
	cert_expires_at: absent(ms),
	views: list(obj<ProbeView>({ node: host, ok: bool, since }))
});

const svc = obj<Service>({
	name: service,
	machine: host,
	unit: absent(
		obj<UnitStatus>({
			name: str,
			state: oneOf('active', 'activating', 'inactive', 'failed', 'unknown'),
			since,
			timer: absent(obj<Timer>({ active: bool, ran_at: absent(ms) }))
		})
	),
	probes: list(probe),
	heartbeat: absent(
		obj<Heartbeat>({
			metric: str,
			within_ms: num,
			state: oneOf('fresh', 'late', 'missing', 'unknown'),
			healthy_at: absent(ms)
		})
	)
});

const serviceId = obj<ServiceId>({ name: service, machine: host });

const alert = obj<Alert>({
	id: alertId,
	rule: str,
	severity: oneOf('page', 'info'),
	state: tagged<Alert['state']>({ firing: none, resolved: obj({ at: ms }) }),
	starts_at: ms,
	machine: absent(host),
	service: absent(serviceId),
	summary: str,
	seen_by: list(host),
	labels: byName(str)
});

const value = absent(num);
const values = list(value);

const pulse = obj<Pulse>({
	at: ms,
	machines: byName(
		obj<Vitals>({
			cpu: value,
			mem: value,
			disk: value,
			swap: value,
			load1: value,
			rx: value,
			tx: value,
			read: value,
			write: value,
			temp: value
		})
	),
	latency: byName(num)
});

const snapshot = obj<Snapshot>({
	schema: num,
	served_by: host,
	nodes: list(node),
	machines: list(machine),
	services: list(svc),
	alerts: list(alert),
	pulse
});

const streamEvent = tagged<StreamEvent>({
	fleet: snapshot,
	change: obj<Change>({
		nodes: absent(list(node)),
		machines: some(machine),
		services: some(svc),
		alerts: absent(list(alert))
	}),
	pulse,
	expired: none
} as Cases<StreamEvent>);

const level: Parser<Level> = oneOf('error', 'warn', 'info', 'debug');
const logLine = obj<LogLine>({
	id: str,
	at: ms,
	machine: host,
	unit: str,
	level,
	text: str,
	fields: optional(list(tuple<[string, string]>(str, str))),
	more: optional(bool)
});

const timelineEntry = tagged<TimelineEntry>({
	pending: obj({ at: ms, node: host }),
	firing: obj({ at: ms, node: host }),
	resolved: obj({ at: ms, node: host }),
	notified: obj({ at: ms, by: host, resolved: bool })
});

const json = (text: string, at: string): unknown => {
	try {
		return JSON.parse(text);
	} catch {
		return fail(at, 'JSON');
	}
};

/** one message of `GET /api/stream` */
export const parseStreamEvent = (text: string) => streamEvent(json(text, 'stream'), 'stream');
/** one message of `GET /api/logs/tail` */
export const parseLogEvent = (text: string) =>
	tagged<LogEvent>({ lines: obj({ lines: list(logLine) }), expired: none } as Cases<LogEvent>)(
		json(text, 'tail'),
		'tail'
	);

export const parseSnapshot: Parser<Snapshot> = snapshot;
export const parseTrends: Parser<Trends> = obj<Trends>({
	from: ms,
	step_ms: num,
	points: num,
	machines: list(
		obj<MachineTrend>({
			name: host,
			up: values,
			cpu: values,
			mem: values,
			disk: values,
			swap: values,
			load: values,
			temp: values,
			rx: values,
			tx: values,
			read: values,
			write: values
		})
	),
	services: list(obj<ServiceTrend>({ name: service, machine: host, up: values, latency: values }))
});
export const parseLatency: Parser<Latency> = obj<Latency>({
	from: ms,
	step_ms: num,
	points: num,
	nodes: list(obj<NodeLatency>({ node: host, values, failing: list(tuple<[Ms, Ms]>(ms, ms)) }))
});
export const parseLogPage: Parser<LogPage> = obj<LogPage>({
	lines: list(logLine),
	before: absent(str),
	searched_to: ms
});
export const parseLogContext: Parser<LogContext> = obj<LogContext>({
	newer: list(logLine),
	line: logLine,
	older: list(logLine)
});
export const parseLogVolume: Parser<LogVolume> = obj<LogVolume>({
	from: ms,
	step_ms: num,
	error: list(num),
	warn: list(num),
	other: list(num)
});
export const parseLogSources: Parser<LogSource[]> = list(
	obj<LogSource>({
		machine: host,
		unit: str,
		service: absent(service),
		lines: num,
		errors: num
	})
);
export const parseAlertDetail: Parser<AlertDetail> = obj<AlertDetail>({
	alert,
	timeline: list(timelineEntry)
});
export const parseAlerts: Parser<Alert[]> = list(alert);
export const parseHello: Parser<Hello> = obj<Hello>({ signin: list(str), build: str, schema: num });
export const parseSignedIn: Parser<SignedIn> = obj<SignedIn>({
	token: str,
	viewer: obj<Viewer>({ login: str, device: str, expires_at: ms })
});
export const parsePushView: Parser<PushView> = obj<PushView>({
	key: str,
	subscribed: list(str),
	edit: absent(str)
});
