import { expect, test } from 'vitest';
import type { Alert, Machine, Service, ServiceTrend, Vitals } from '#lib/wire/model.ts';
import { DAY, HOUR } from './format.ts';
import { watch } from './watch.ts';

const lab = {
	name: 'lab',
	hardware: { cores: 16 },
	state: { kind: 'up' }
} as unknown as Machine;
const seen = (more: object) => ({
	machines: [lab],
	services: [] as Service[],
	alerts: [] as Alert[],
	vitals: () => ({ disk: 0.5, mem: 0.5, load1: 1, temp: null }) as Vitals,
	trends: null,
	trend: () => null,
	now: 0,
	...more
});
const says = (more: object, was?: Set<string>) => watch(seen(more), was).map((w) => w.say);

test('a machine short of something is worth a look, with the reading that says so', () => {
	const vitals = () => ({ disk: 0.881, mem: 0.95, load1: 31, temp: 90 }) as Vitals;
	expect(says({ vitals })).toEqual([
		'lab disk is 88% full',
		'lab memory is 95% full',
		'lab load is 31 on 16 cores',
		'lab is at 90°'
	]);
});

test('what is far over its limit leads', () => {
	const vitals = () => ({ disk: 0.5, mem: 0.93, load1: 1, temp: null }) as Vitals;
	const full = { ...lab, name: 'altar' } as Machine;
	const of = (name: string) => (name === 'altar' ? { ...vitals(), disk: 0.95 } : vitals());
	expect(
		watch(seen({ machines: [lab, full], vitals: of })).map((w) => [w.health, w.say])[0]
	).toEqual(['bad', 'altar disk is 95% full']);
});

test('a reading at the edge of its limit does not come and go', () => {
	const vitals = () => ({ disk: 0.84, mem: null, load1: null, temp: null }) as Vitals;
	expect(says({ vitals })).toEqual([]);
	expect(says({ vitals }, new Set(['disk lab']))).toEqual(['lab disk is 84% full']);
});

test('what an alert says already is not said again', () => {
	const vitals = () => ({ disk: 0.95, mem: null, load1: null, temp: null }) as Vitals;
	const alert = {
		rule: 'DiskAlmostFull',
		machine: 'lab',
		state: { kind: 'firing' },
		labels: {}
	} as unknown as Alert;
	expect(says({ vitals, alerts: [alert] })).toEqual([]);
});

test('a certificate counts once however many services show it', () => {
	const probes = [{ target: 'https://web.example/a', cert_expires_at: 9.5 * DAY }];
	const services = ['a', 'b'].map((name) => ({ name, machine: 'lab', probes }));
	expect(says({ services })).toEqual(['web.example certificate has 9 days']);
});

test('a service that drops checks lately is worth a look, and one that did before is not', () => {
	const services = [{ name: 'nfs', machine: 'lab', probes: [{ cert_expires_at: null }] }];
	const trends = { from: 0, step_ms: HOUR };
	const trend = (up: number[]) => () => ({ up }) as ServiceTrend;
	expect(says({ services, trends, trend: trend([1, 1, 1, 1, 1, 1, 1, 0.7]) })).toEqual([
		'nfs failed 5% of checks in 6h'
	]);
	expect(says({ services, trends, trend: trend([0, 0, 1, 1, 1, 1, 1, 1]) })).toEqual([]);
});
