import { describe, expect, test } from 'vitest';
import type { Alert } from '#lib/wire/model.ts';
import { incidents, repeats } from './incidents.ts';

const MIN = 60_000;
const alert = (rule: string, machine: string | null, from: number, to: number | null) =>
	({
		id: `${rule} ${from}`,
		rule,
		severity: 'page',
		state: to === null ? { kind: 'firing' } : { kind: 'resolved', at: to * MIN },
		starts_at: from * MIN,
		machine,
		service: null,
		summary: '',
		seen_by: [],
		labels: {}
	}) as unknown as Alert;

const rules = (alerts: Alert[], now = 1000) =>
	incidents(alerts, now * MIN).map((i) => [i.lead.rule, ...i.rest.map((a) => a.rule)]);

describe('what one machine did at once is one incident', () => {
	test('led by the machine going down, whatever fired first', () => {
		expect(
			rules([
				alert('ServiceUnreachable', 'oracle-1', 10, 40),
				alert('MachineDown', 'oracle-1', 12, 39),
				alert('ServiceStale', 'oracle-1', 30, 41)
			])
		).toEqual([['MachineDown', 'ServiceUnreachable', 'ServiceStale']]);
	});

	test('and lasts until the last of it ends', () => {
		const [incident] = incidents(
			[alert('MachineDown', 'lab', 10, 20), alert('ServiceStale', 'lab', 15, null)],
			60 * MIN
		);
		expect([incident.from, incident.to]).toEqual([10 * MIN, null]);
	});

	test('but another machine, or another day, is another incident', () => {
		expect(
			rules([
				alert('MachineDown', 'lab', 10, 20),
				alert('MachineDown', 'altar', 10, 20),
				alert('MachineDown', 'lab', 500, 520)
			])
		).toHaveLength(3);
	});

	test('and a long quiet alert does not swallow what happens beside it', () => {
		expect(
			rules([alert('CertExpiring', 'oracle-2', 0, null), alert('UnitFailed', 'oracle-2', 300, 310)])
		).toEqual([['CertExpiring'], ['UnitFailed']]);
	});
});

test('what still fires comes first, then the newest', () => {
	expect(
		rules([
			alert('A', 'lab', 10, null),
			alert('B', 'altar', 90, 100),
			alert('C', 'altar', 200, 210)
		])
	).toEqual([['A'], ['C'], ['B']]);
});

test('the same thing going wrong again within a day is told once', () => {
	const day = 24 * 60;
	const at = new Date(2026, 0, 5).getTime() / MIN;
	const over = incidents(
		[
			alert('LogsBacklog', 'lab', at + 60, at + 70),
			alert('LogsBacklog', 'lab', at + 300, at + 310),
			alert('LogsBacklog', 'altar', at + 200, at + 210),
			alert('LogsBacklog', 'lab', at - day, at - day + 10)
		],
		(at + day) * MIN
	);
	expect(repeats(over).map((times) => [times[0].lead.machine, times.length])).toEqual([
		['lab', 2],
		['altar', 1],
		['lab', 1]
	]);
});
