/**
 * How a machine or a service stood at an earlier moment, read from the history of the window.
 * It knows less than the present does: a share of answered checks, not who failed them.
 */
import type { Alert, Machine, MachineTrend, Ms, Service, ServiceTrend } from '#lib/wire/model.ts';
import { missed } from './checks.ts';
import { and, count } from './format.ts';
import { at as valueAt, indexAt, nearest, timeAt, type Grid } from './grid.ts';
import { alertTitle, gravity, type Health } from './status.ts';

export type Presence = 'up' | 'down' | 'resting';

export function machineStood(
	m: Machine,
	grid: Grid | null,
	trend: MachineTrend | null,
	at: Ms
): { kind: Presence | 'unknown'; since: Ms | null } {
	const share = grid && trend ? valueAt(grid, trend.up, at) : null;
	const booted = m.state.kind === 'up' ? m.state.booted_at : null;
	if (share !== null && share >= 0.5)
		return { kind: 'up', since: booted !== null && booted <= at ? booted : null };
	if (!grid || !trend || trend.up.every((v) => v === null))
		return { kind: m.always_on ? 'unknown' : 'resting', since: null };
	// it was away: since the step after it last answered
	let i = Math.min(trend.up.length - 1, indexAt(grid, at));
	while (i >= 0 && (trend.up[i] ?? 0) < 0.5) i--;
	return {
		kind: m.always_on ? 'down' : 'resting',
		since: i >= 0 ? Math.min(at, timeAt(grid, i)) : null
	};
}

export function serviceStood(
	s: Service,
	grid: Grid | null,
	trend: ServiceTrend | null,
	at: Ms
): { health: Health; share: number | null; latency: number | null } {
	const i = grid && trend && nearest(grid, trend.up, at);
	if (!grid || !trend || i === null) return { health: 'unknown', share: null, latency: null };
	const share = trend.up[i]!;
	const health = share < 0.5 ? 'bad' : missed(grid, trend.up)[i] ? 'warn' : 'ok';
	return { health, share, latency: valueAt(grid, trend.latency, at) };
}

/** the fleet in one sentence, as it stood: what fired then, and what its checks say beside it */
export function fleetStood(
	machines: readonly { name: string; kind: string }[],
	services: readonly { name: string; machine: string; health: Health }[],
	fired: readonly Alert[] = []
): { health: 'ok' | 'warn' | 'bad'; title: string; where: string | null } {
	const say = (names: string[], one: string, did: string) =>
		`${names.length > 2 ? count(names.length, one) : and(names)} ${did}`;
	const down = machines.filter((m) => m.kind === 'down').map((m) => m.name);
	if (down.length)
		return { health: 'bad', title: say(down, 'machine', 'did not answer'), where: null };
	const alerts = new Map(fired.map((a) => [`${alertTitle(a)} ${a.machine}`, a]));
	const told = (s: { name: string; machine: string }) =>
		fired.some((a) => a.service?.name === s.name && a.service.machine === s.machine);
	const of = (health: Health) =>
		services.filter((s) => s.health === health && !told(s)).map((s) => s.name);
	const bad = of('bad');
	const warn = of('warn');
	const all = alerts.size + bad.length + warn.length;
	if (!all) return { health: 'ok', title: 'Everything was up', where: null };
	const health = bad.length || gravity(...alerts.values()) === 'bad' ? 'bad' : 'warn';
	if (alerts.size) {
		if (all > 1) return { health, title: `${all} things were wrong`, where: null };
		const [alert] = alerts.values();
		const title = alertTitle(alert);
		const { machine } = alert;
		return { health, title, where: machine && !title.includes(machine) ? machine : null };
	}
	return bad.length
		? { health, title: say(bad, 'service', 'did not answer'), where: null }
		: { health, title: say(warn, 'service', 'missed checks'), where: null };
}
