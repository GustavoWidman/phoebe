import { describe, expect, test } from 'vitest';
import type { Alert, Machine, Node, Service } from '#lib/wire/model.ts';
import { machineVerdict, problems, reach, serviceVerdict } from './status.ts';

type Loose<T> = { [K in keyof T]?: unknown };
const service = (more: Loose<Service> = {}) =>
	({ name: 'web', machine: 'lab', unit: null, probes: [], heartbeat: null, ...more }) as Service;
const unit = (state: string, since: number | null = null, name = 'web.service') => ({
	name,
	state,
	since
});
const probe = (views: Record<string, boolean>) => ({
	kind: 'http',
	target: 'https://web.example',
	tls: true,
	cert_expires_at: null,
	views: Object.entries(views).map(([node, ok], i) => ({ node, ok, since: ok ? null : 100 + i }))
});
const heartbeat = (state: string) => ({ metric: 'm', within_ms: 1, state, healthy_at: 7 });
const machine = (name: string, state: unknown) =>
	({ name, os: 'nixos', always_on: true, hardware: null, state }) as Machine;
const up = (failed: { name: string; since: number | null }[] = []) => ({
	kind: 'up',
	since: null,
	booted_at: 1,
	units: { active: 9, failed },
	volumes: []
});
const alert = (more: Loose<Alert>) =>
	({
		id: 'a1',
		rule: 'MachineDown',
		severity: 'page',
		state: { kind: 'firing' },
		starts_at: 50,
		machine: 'lab',
		service: null,
		summary: '',
		seen_by: [],
		labels: {},
		...more
	}) as Alert;

describe('a service', () => {
	const health = (more: Loose<Service>) => serviceVerdict(service(more)).health;

	test('is bad when its unit failed, whatever its probes say', () => {
		expect(health({ unit: unit('failed'), probes: [probe({ lab: true })] })).toBe('bad');
	});
	test('is worth a look while some nodes cannot reach it, and bad once none can', () => {
		const some = service({ probes: [probe({ lab: true, altar: false })] });
		expect(serviceVerdict(some)).toMatchObject({
			health: 'warn',
			say: 'altar cannot reach it',
			since: 101
		});
		expect(health({ probes: [probe({ lab: false, altar: false })] })).toBe('bad');
	});
	test('fails with its heartbeat, unless nobody can read it', () => {
		expect(
			['fresh', 'late', 'missing', 'unknown'].map((s) => health({ heartbeat: heartbeat(s) }))
		).toEqual(['ok', 'bad', 'bad', 'unknown']);
	});
	test('that answers is up, though its unit is stopped or out of sight', () => {
		const probes = [probe({ lab: true })];
		expect(health({ unit: unit('inactive'), probes })).toBe('ok');
		expect(health({ unit: unit('unknown'), probes })).toBe('ok');
		expect(health({ unit: unit('inactive') })).toBe('warn');
		expect(health({ unit: unit('unknown') })).toBe('unknown');
	});
	test('that is a job on a timer is well while it runs and while it waits', () => {
		const job = (state: string, active = true) =>
			serviceVerdict(service({ unit: { ...unit(state, 7), timer: { active, ran_at: 7 } } }));
		expect(job('inactive')).toMatchObject({ health: 'ok', say: 'Waiting for its next run' });
		expect(job('activating')).toMatchObject({ health: 'ok', say: 'Running' });
		expect(job('failed').health).toBe('bad');
		expect(job('inactive', false)).toMatchObject({
			health: 'warn',
			title: 'The timer of web is stopped'
		});
		expect(health({ unit: unit('activating') })).toBe('warn');
	});
	test('counts a node that fails one of two probes as one that cannot reach it', () => {
		const r = reach(service({ probes: [probe({ lab: true }), probe({ lab: false })] }));
		expect(r).toEqual({ ok: [], failing: ['lab'], since: 100 });
	});
});

test('a machine that may be off is at rest, not down', () => {
	expect(machineVerdict(machine('desk', { kind: 'resting', since: null })).health).toBe('rest');
	expect(machineVerdict(machine('lab', { kind: 'down', since: 3 })).health).toBe('bad');
	expect(machineVerdict(machine('lab', up([{ name: 'x.service', since: 3 }])))).toEqual({
		health: 'warn',
		say: 'x.service failed',
		since: 3
	});
});

describe('what is wrong', () => {
	const fleet = (more: { alerts?: Alert[]; machines?: Machine[]; services?: Service[] }) =>
		problems({ alerts: [], machines: [], services: [], nodes: [] as Node[], ...more });

	test('is nothing while all is well', () => {
		expect(
			fleet({
				machines: [machine('lab', up()), machine('desk', { kind: 'resting', since: null })],
				services: [service({ unit: unit('active') })],
				alerts: [alert({ state: { kind: 'resolved', at: 60 } })]
			})
		).toEqual([]);
	});

	test('is said once, by the alert when there is one', () => {
		const down = machine('lab', { kind: 'down', since: 40 });
		const [only, ...others] = fleet({
			machines: [down],
			services: [service({ probes: [probe({ altar: false })] })],
			alerts: [alert({})]
		});
		expect(others).toEqual([]);
		expect(only).toMatchObject({ title: 'lab is down', where: null, href: '/alerts/a1' });
	});

	test('shows before any alert fires, and a unit of a service as that service', () => {
		const failed = ['web.service', 'backup.service'].map((name) => ({ name, since: 30 }));
		expect(
			fleet({
				machines: [machine('lab', up(failed))],
				services: [service({ unit: unit('failed', 30) })]
			}).map((p) => [p.health, p.title, p.href])
		).toEqual([
			['bad', 'web failed', '/machines/lab/services/web'],
			['warn', 'backup.service failed', '/machines/lab']
		]);
	});

	test('leads with the worst, then with the newest', () => {
		expect(
			fleet({
				alerts: [
					alert({ id: 'cert', severity: 'info', starts_at: 90, machine: null }),
					alert({ id: 'old', starts_at: 10, machine: 'altar' }),
					alert({ id: 'new', starts_at: 80 })
				]
			}).map((p) => p.key)
		).toEqual(['new', 'old', 'cert']);
	});
});
