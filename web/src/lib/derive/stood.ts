/**
 * How a machine or a service stood at an earlier moment, read from the history of the window.
 * It knows less than the present does: a share of answered checks, not who failed them.
 */
import type { Machine, MachineTrend, Ms, Service, ServiceTrend } from '#lib/wire/model.ts';
import { and, count } from './format.ts';
import { at as valueAt, indexAt, passing, timeAt, type Grid } from './grid.ts';
import type { Health } from './status.ts';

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
	const share = grid && trend ? valueAt(grid, trend.up, at) : null;
	const latency = grid && trend ? valueAt(grid, trend.latency, at) : null;
	const well = passing(grid?.step_ms ?? 1);
	const health = share === null ? 'unknown' : share < 0.5 ? 'bad' : share < well ? 'warn' : 'ok';
	return { health, share, latency };
}

/** the fleet in one sentence, as it stood */
export function fleetStood(
	machines: readonly { name: string; kind: string }[],
	services: readonly { name: string; machine: string; health: Health }[]
): { health: 'ok' | 'warn' | 'bad'; title: string } {
	const say = (names: string[], one: string, did: string) =>
		`${names.length > 2 ? count(names.length, one) : and(names)} ${did}`;
	const down = machines.filter((m) => m.kind === 'down').map((m) => m.name);
	if (down.length) return { health: 'bad', title: say(down, 'machine', 'did not answer') };
	const of = (health: Health) => services.filter((s) => s.health === health).map((s) => s.name);
	const bad = of('bad');
	if (bad.length) return { health: 'bad', title: say(bad, 'service', 'did not answer') };
	const warn = of('warn');
	if (warn.length) return { health: 'warn', title: say(warn, 'service', 'missed checks') };
	return { health: 'ok', title: 'Everything was up' };
}
