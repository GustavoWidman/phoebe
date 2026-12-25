import { describe, expect, test } from 'vitest';
import type { Alert, LogVolume, Machine, Service, Trends } from '#lib/wire/model.ts';
import { during, moments, neighbour } from './moments.ts';

const MIN = 60_000;
const T = 1_000_000 * MIN;
const N = 48;
const fill = (v: number | null, except: Record<number, number | null> = {}) =>
	Array.from({ length: N }, (_, i) => (i in except ? except[i] : v));

const machine = (name: string, always_on = true) =>
	({
		name,
		always_on,
		state: { kind: 'up', since: null, booted_at: 0, units: { active: 1, failed: [] }, volumes: [] }
	}) as unknown as Machine;
const service = (name: string, on: string) =>
	({ name, machine: on, probes: [{}] }) as unknown as Service;
const trends = (
	machines: Record<string, (number | null)[]>,
	services: Record<string, (number | null)[]> = {}
) =>
	({
		from: T,
		step_ms: 30 * MIN,
		points: N,
		machines: Object.entries(machines).map(([name, up]) => ({ name, up })),
		services: Object.entries(services).map(([key, up]) => {
			const [on, name] = key.split('/');
			return { name, machine: on, up };
		})
	}) as unknown as Trends;
const found = (seen: Partial<Parameters<typeof moments>[0]>) =>
	moments({ trends: null, alerts: [], volume: null, machines: [], services: [], ...seen });

describe('a machine', () => {
	test('that stops answering is a moment, and one that may be off is not', () => {
		const off = fill(1, { 10: null, 11: null });
		const list = found({
			trends: trends({ lab: off, laptop: off }),
			machines: [machine('lab'), machine('laptop', false)]
		});
		expect(list.map((m) => [m.title, m.say, m.health])).toEqual([
			['lab did not answer', 'for 1h', 'bad']
		]);
	});

	test('says nothing before its first reading', () => {
		const late = fill(1, Object.fromEntries(Array.from({ length: 20 }, (_, i) => [i, null])));
		expect(found({ trends: trends({ lab: late }), machines: [machine('lab')] })).toEqual([]);
	});

	test('that went down explains the checks its services missed', () => {
		const list = found({
			trends: trends({ lab: fill(1, { 10: 0 }) }, { 'lab/nfs': fill(1, { 10: 0.1 }) }),
			machines: [machine('lab')],
			services: [service('nfs', 'lab')]
		});
		expect(list.map((m) => m.title)).toEqual(['lab did not answer']);
	});
});

describe('a service', () => {
	const seen = (up: (number | null)[], alerts: Alert[] = []) =>
		found({ trends: trends({}, { 'lab/nfs': up }), services: [service('nfs', 'lab')], alerts });

	test('missing a few checks is one moment until it stops missing them', () => {
		expect(seen(fill(1, { 5: 0.9, 7: 0.9 })).map((m) => [m.title, m.say])).toEqual([
			['nfs missed checks', '7% failed over 1h 30m']
		]);
		expect(seen(fill(0.98))).toEqual([]);
	});

	test('one route of many that fails for a while is a moment, one lost check is not', () => {
		const at = (up: (number | null)[]) => {
			const t = { ...trends({}, { 'lab/nfs': up }), step_ms: 6 * MIN, points: up.length };
			return found({ trends: t, services: [service('nfs', 'lab')] }).map((m) => m.say);
		};
		const day = Array(240).fill(1);
		expect(at(day.with(100, 0.95))).toEqual([]);
		expect(at(day.with(237, 0.9375).with(238, 0.9375).with(239, 0.9375))).toEqual([
			'6% failed over 18m'
		]);
	});

	test('is told by its alert when there was one', () => {
		const alert = {
			id: 'a',
			rule: 'ServiceUnreachable',
			severity: 'page',
			state: { kind: 'resolved', at: T + 200 * MIN },
			starts_at: T + 150 * MIN,
			machine: 'lab',
			service: { name: 'nfs', machine: 'lab' },
			labels: {}
		} as unknown as Alert;
		expect(seen(fill(1, { 5: 0 }), [alert]).map((m) => [m.title, m.say])).toEqual([
			['nfs cannot be reached', 'for 50m']
		]);
	});
});

test('a burst in the logs stands out from what is usual', () => {
	const quiet = Array(N).fill(1000);
	const volume: LogVolume = {
		from: T,
		step_ms: 30 * MIN,
		error: Array(N).fill(1),
		warn: Array(N).fill(0),
		other: quiet.map((v, i) => (i === 20 ? 90_000 : v))
	};
	expect(found({ volume }).map((m) => [m.title, m.say])).toEqual([
		['90,001 log lines', 'in 30m, usually 1,001']
	]);
});

test('lines that come round again and again are no burst', () => {
	const volume: LogVolume = {
		from: T,
		step_ms: 30 * MIN,
		error: Array.from({ length: N }, (_, i) => (i === 21 ? 90 : i % 3 ? 0 : 40)),
		warn: Array(N).fill(0),
		other: Array(N).fill(10)
	};
	expect(found({ volume }).map((m) => m.title)).toEqual(['90 errors logged']);
});

test('stepping goes from one to the next, and says what was going on', () => {
	const list = found({
		trends: trends({}, { 'lab/nfs': fill(1, { 5: 0.5, 30: 0.5 }) }),
		services: [service('nfs', 'lab')]
	});
	const now = T + N * 30 * MIN;
	const [late, early] = list;
	expect(neighbour(list, now, now, -1)).toBe(late);
	expect(neighbour(list, late.from + 12 * MIN, now, -1)).toBe(early);
	expect(neighbour(list, early.from + 12 * MIN, now, 1)).toBe(late);
	expect(neighbour(list, now, now, 1)).toBeNull();
	expect(during(list, early.from + MIN)).toBe(early);
	expect(during(list, T)).toBeNull();
});
