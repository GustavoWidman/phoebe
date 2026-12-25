import { expect, test } from 'vitest';
import type { Alert, Machine, MachineTrend, Service, ServiceTrend } from '#lib/wire/model.ts';
import { fleetStood, machineStood, serviceStood } from './stood.ts';

const grid = { from: 0, step_ms: 10 };
const machine = (always_on: boolean, state: unknown) => ({ always_on, state }) as Machine;
const up = (values: (number | null)[]) => ({ up: values }) as MachineTrend;

test('a machine is up since it booted, unless it booted later', () => {
	const m = machine(true, { kind: 'up', booted_at: 25 });
	expect(machineStood(m, grid, up([1, 1, 1, 1, 1]), 40)).toEqual({ kind: 'up', since: 25 });
	expect(machineStood(m, grid, up([1, 1, 1, 1, 1]), 20)).toEqual({ kind: 'up', since: null });
});

test('one that was away is down or at rest, since it last answered', () => {
	const values = up([1, 1, 0, null, null]);
	const now = { kind: 'up', booted_at: 100 };
	expect(machineStood(machine(true, now), grid, values, 40)).toEqual({ kind: 'down', since: 10 });
	expect(machineStood(machine(false, now), grid, values, 40).kind).toBe('resting');
	expect(machineStood(machine(true, now), grid, up([null, null]), 10).kind).toBe('unknown');
});

test('a service stands by the share of its checks that passed', () => {
	const step_ms = 10 * 60_000;
	const trend = { up: [1, 0.98, 0.8, 0.2, null, null, null], latency: [4, 5, null, null] };
	const health = (step: number) =>
		serviceStood(
			{} as Service,
			{ from: 0, step_ms },
			trend as unknown as ServiceTrend,
			step * step_ms
		).health;
	expect([0, 1, 2, 3, 6].map(health)).toEqual(['ok', 'ok', 'warn', 'bad', 'unknown']);
});

test('the fleet stands by the worst in it, named while there are few', () => {
	const m = (name: string, kind = 'up') => ({ name, kind });
	const s = (name: string, health: 'ok' | 'warn' | 'bad') => ({ name, machine: 'lab', health });
	expect(fleetStood([m('lab')], [s('nfs', 'ok')]).title).toBe('Everything was up');
	expect(fleetStood([m('lab')], [s('nfs', 'warn')]).title).toBe('nfs missed checks');
	expect(fleetStood([m('lab')], [s('nfs', 'bad'), s('mail', 'bad')]).title).toBe(
		'nfs and mail did not answer'
	);
	expect(fleetStood([m('lab', 'down'), m('altar')], [s('nfs', 'bad')])).toMatchObject({
		health: 'bad',
		title: 'lab did not answer'
	});
	const many = ['a', 'b', 'c'].map((n) => s(n, 'warn'));
	expect(fleetStood([], many).title).toBe('3 services missed checks');
});

test('what fired then counts, once with the service it is about', () => {
	const fired = (rule: string, machine: string, service: string | null = null) =>
		({
			rule,
			machine,
			service: service && { machine, name: service },
			severity: 'page',
			labels: {}
		}) as unknown as Alert;
	const s = (name: string, health: 'ok' | 'bad') => ({ name, machine: 'lab', health });
	const one = fleetStood([], [s('nfs', 'bad'), s('mail', 'ok')], [fired('Odd', 'lab', 'nfs')]);
	expect(one).toEqual({ health: 'bad', title: 'Odd', where: 'lab' });
	expect(fleetStood([], [s('mail', 'bad')], [fired('Odd', 'lab', 'nfs')]).title).toBe(
		'2 things were wrong'
	);
	// a service checked in two places fires twice
	const twice = [fired('Odd', 'lab', 'nfs'), fired('Odd', 'lab', 'nfs')];
	expect(fleetStood([], [], twice).title).toBe('Odd');
});
