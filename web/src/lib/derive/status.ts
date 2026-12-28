/**
 * What the state of each thing means, decided once: how a machine and a service are doing, and
 * what is wrong with the fleet right now. Screens show what this file says and decide nothing
 * about status themselves.
 */
import type { Alert, Hostname, Machine, Ms, Node, Service, ServiceId } from '#lib/wire/model.ts';
import { and, count } from './format.ts';

export type Health =
	| 'ok'
	/** worth a look, and working */
	| 'warn'
	/** not working */
	| 'bad'
	/** a machine that may be off, and is */
	| 'rest'
	/** nothing is known: its machine does not answer */
	| 'unknown';

export const isFiring = (a: Alert) => a.state.kind === 'firing';
/** how grave it is, or was: a `page` alert reaches the phone, the others only show here */
export const gravity = (...alerts: readonly Alert[]): 'bad' | 'warn' =>
	alerts.some((a) => a.severity === 'page') ? 'bad' : 'warn';
/** when it ended, or `now` while it fires */
export const endOf = (a: Alert, now: Ms) => (a.state.kind === 'resolved' ? a.state.at : now);

const sameService = (a: Pick<ServiceId, 'machine' | 'name'>, b: typeof a) =>
	a.machine === b.machine && a.name === b.name;

/** the host part of a probe target, a URL or `host:port` */
export const hostOf = (target: string) =>
	target.replace(/^[a-z]+:\/\//, '').replace(/[/:?].*$/, '');

/** a probe target short enough to name it: without its scheme, its query and a bare slash */
export const targetName = (target: string) =>
	target
		.replace(/^[a-z]+:\/\//, '')
		.replace(/\?.*$/, '')
		.replace(/\/$/, '');

/** what an alert says happened; a rule this table does not know shows its name */
const TITLES: Record<string, (a: Alert) => string | null | undefined> = {
	UnitFailed: (a) => `${a.labels.name ?? a.service?.name ?? 'A unit'} failed`,
	MachineDown: (a) => a.machine && `${a.machine} is down`,
	ServiceUnreachable: (a) => {
		const name = a.service?.name ?? a.labels.service;
		return name && `${name} cannot be reached`;
	},
	CertExpiring: (a) =>
		a.labels.target && `The certificate of ${hostOf(a.labels.target)} is about to expire`,
	DiskAlmostFull: (a) => `${volume(a)} is almost full`,
	DiskFillingFast: (a) => `${volume(a)} is filling up fast`,
	NodeUnhealthy: (a) => a.machine && `${a.labels.job ?? 'A store'} does not answer on ${a.machine}`,
	LogsBacklog: (a) => a.machine && `Logs are piling up on ${a.machine}`,
	ServiceStale: (a) => {
		const name = a.service?.name ?? a.labels.service;
		return name && `${name} has gone quiet`;
	}
};
const volume = (a: Alert) =>
	a.labels.mountpoint ? `The volume ${a.labels.mountpoint}` : 'The disk';
export const alertTitle = (a: Alert) => TITLES[a.rule]?.(a) || a.rule;

/** the nodes that could not reach a service, of those that tried */
export interface Reach {
	ok: Hostname[];
	failing: Hostname[];
	/** when the first of the failing started to */
	since: Ms | null;
}

export function reach(s: Service): Reach | null {
	const nodes = new Map<Hostname, { ok: boolean; since: Ms | null }>();
	for (const probe of s.probes)
		for (const view of probe.views) {
			const had = nodes.get(view.node);
			if (!had || (had.ok && !view.ok)) nodes.set(view.node, view);
		}
	if (!nodes.size) return null;
	const failing = [...nodes].filter(([, v]) => !v.ok);
	const since = failing.flatMap(([, v]) => (v.since === null ? [] : [v.since]));
	return {
		ok: [...nodes].filter(([, v]) => v.ok).map(([n]) => n),
		failing: failing.map(([n]) => n),
		since: since.length ? Math.min(...since) : null
	};
}

/** how a thing does, and why in a few words */
export interface Verdict {
	health: Health;
	/** said next to its name */
	say: string;
	since: Ms | null;
}

/** what tells how a service did over time, and how its share of good time is said */
export function evidence(s: Service): { of: string; good: string; bad: string } {
	if (s.probes.length) return { of: 'Checks passed', good: 'passed', bad: 'of checks failed' };
	if (s.heartbeat) return { of: 'Heartbeat on time', good: 'on time', bad: 'of the time silent' };
	if (s.unit?.timer) return { of: 'Job healthy', good: 'healthy', bad: 'of the time not healthy' };
	return { of: 'Unit running', good: 'running', bad: 'of the time not running' };
}

export function serviceVerdict(s: Service): Verdict & { title: string } {
	/** `title` is the same said where the service is not already named */
	const verdict = (health: Health, since: Ms | null, say: string, title = '') => ({
		health,
		since,
		say,
		title: title || `${s.name}: ${say}`
	});
	const unit = s.unit?.state;
	const timer = s.unit?.timer;
	const since = s.unit?.since ?? null;
	if (unit === 'failed') return verdict('bad', since, 'Its unit failed', `${s.name} failed`);
	const r = reach(s);
	if (r?.failing.length) {
		if (!r.ok.length)
			return verdict('bad', r.since, 'No node reaches it', `No node reaches ${s.name}`);
		const who = and(r.failing);
		return verdict('warn', r.since, `${who} cannot reach it`, `${who} cannot reach ${s.name}`);
	}
	const beat = s.heartbeat;
	if (beat?.state === 'late')
		return verdict('bad', beat.healthy_at, 'Its heartbeat is late', `${s.name} has gone quiet`);
	if (beat?.state === 'missing')
		return verdict('bad', beat.healthy_at, 'It sends no heartbeat', `${s.name} has gone quiet`);
	if (unit === 'activating' && !timer)
		return verdict('warn', since, 'Its unit is starting', `${s.name} is starting`);
	// what every node reaches is up, whatever its unit says
	if (r) return verdict('ok', unit === 'active' ? since : null, 'Up');
	// a job is starting for as long as it runs, and inactive until its timer starts it again
	if (unit === 'activating') return verdict('ok', since, 'Running');
	if (unit === 'inactive' && timer?.active) return verdict('ok', since, 'Waiting for its next run');
	if (unit === 'inactive')
		return timer
			? verdict('warn', since, 'Its timer is stopped', `The timer of ${s.name} is stopped`)
			: verdict('warn', since, 'Its unit is stopped', `${s.name} is stopped`);
	if (unit === 'unknown' || (!unit && beat?.state === 'unknown'))
		return verdict('unknown', null, 'Its machine does not answer');
	return verdict('ok', since, 'Up');
}

export function machineVerdict(m: Machine): Verdict {
	switch (m.state.kind) {
		case 'down':
			return { health: 'bad', say: 'Down', since: m.state.since };
		case 'resting':
			return { health: 'rest', say: 'Resting', since: m.state.since };
		case 'up': {
			const failed = m.state.units?.failed ?? [];
			if (!failed.length) return { health: 'ok', say: 'Up', since: m.state.booted_at };
			return {
				health: 'warn',
				say: failed.length === 1 ? `${failed[0].name} failed` : count(failed.length, 'failed unit'),
				since: failed[0].since
			};
		}
	}
}

/** one thing that is wrong right now, wherever it was noticed */
export interface Problem {
	key: string;
	health: 'bad' | 'warn';
	title: string;
	/** the machine or service it is about, unless the title says it */
	where: string | null;
	since: Ms | null;
	href: string;
	alert: Alert | null;
}

const path = (s: Pick<ServiceId, 'machine' | 'name'>) =>
	`/machines/${encodeURIComponent(s.machine)}/services/${encodeURIComponent(s.name)}`;

/**
 * Everything wrong with the fleet, worst first, then newest first. Alerts lead; what a glance
 * at the state shows and no alert has said yet follows, so the answer to "is anything wrong"
 * does not wait for a rule to fire.
 */
export function problems(fleet: {
	alerts: readonly Alert[];
	machines: readonly Machine[];
	services: readonly Service[];
	nodes: readonly Node[];
}): Problem[] {
	const out: Problem[] = [];
	const firing = fleet.alerts.filter(isFiring);
	const said = new Set<string>();
	for (const alert of firing) {
		const title = alertTitle(alert);
		const where = alert.machine && !title.includes(alert.machine) ? alert.machine : null;
		// a service checked in two places fires twice, and says the same both times
		if (said.has(`${title} ${where}`)) continue;
		said.add(`${title} ${where}`);
		out.push({
			key: alert.id,
			health: gravity(alert),
			title,
			where,
			since: alert.starts_at,
			href: `/alerts/${alert.id}`,
			alert
		});
	}
	const down = new Set<string>();
	const declared = new Set(
		fleet.services.flatMap((s) => (s.unit ? [`${s.machine} ${s.unit.name}`] : []))
	);
	for (const m of fleet.machines) {
		if (m.state.kind === 'down') {
			down.add(m.name);
			if (!firing.some((a) => a.rule === 'MachineDown' && a.machine === m.name))
				out.push({
					key: `machine ${m.name}`,
					health: 'bad',
					title: `${m.name} is down`,
					where: null,
					since: m.state.since,
					href: `/machines/${encodeURIComponent(m.name)}`,
					alert: null
				});
		}
		if (m.state.kind !== 'up') continue;
		for (const unit of m.state.units?.failed ?? []) {
			if (declared.has(`${m.name} ${unit.name}`)) continue;
			if (firing.some((a) => a.machine === m.name && a.labels.name === unit.name)) continue;
			out.push({
				key: `unit ${m.name} ${unit.name}`,
				health: 'warn',
				title: `${unit.name} failed`,
				where: m.name,
				since: unit.since,
				href: `/machines/${encodeURIComponent(m.name)}`,
				alert: null
			});
		}
	}
	for (const s of fleet.services) {
		const v = serviceVerdict(s);
		if (v.health !== 'bad' && v.health !== 'warn') continue;
		if (down.has(s.machine) && v.health === 'bad') continue;
		if (firing.some((a) => a.service && sameService(a.service, s))) continue;
		out.push({
			key: `service ${s.machine}/${s.name}`,
			health: v.health,
			title: v.title,
			where: v.title.includes(s.machine) ? null : s.machine,
			since: v.since,
			href: path(s),
			alert: null
		});
	}
	const rank = { bad: 0, warn: 1 };
	return out.sort((a, b) => rank[a.health] - rank[b.health] || (b.since ?? 0) - (a.since ?? 0));
}

/** machines that answer or should, then the ones that rest, each in the order they were in */
export const byPresence = (machines: readonly Machine[]) => [
	...machines.filter((m) => m.state.kind !== 'resting'),
	...machines.filter((m) => m.state.kind === 'resting')
];
