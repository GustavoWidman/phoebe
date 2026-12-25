import { describe, expect, test } from 'vitest';
import { DAY, HOUR, MINUTE } from '#lib/derive/format.ts';
import { area, path, reach, runs, step, ticks } from './scale.ts';

const x = (i: number) => i * 10;
const y = (v: number) => 100 - v;

describe('the axis of values', () => {
	test('steps by 1, 2 or 5 times a power of ten', () => {
		expect([3, 7, 12, 40, 0.3].map((max) => step(max, 4))).toEqual([1, 2, 5, 10, 0.1]);
	});
	test('runs to 100 % for a fraction, however low it is', () => {
		expect(reach('cpu', 0.04)).toBe(1);
	});
	test('ends at the first round value above what it reaches', () => {
		expect(reach('latency', 230)).toBe(400);
		expect(reach('load', 30.1)).toBe(40);
	});
	test('does not blow noise up to the height of the chart', () => {
		expect(reach('net', 12)).toBeGreaterThanOrEqual(2_500);
		expect(reach('latency', 0)).toBeGreaterThan(1);
	});
});

describe('the axis of time', () => {
	const noon = new Date(2026, 10, 25, 12).getTime();
	test('names round moments, and a day where it starts', () => {
		expect(ticks(noon - 24 * HOUR, noon, 4).map((m) => m.say)).toEqual([
			'12:00',
			'18:00',
			'25 Nov',
			'06:00',
			'12:00'
		]);
		expect(ticks(noon - 7 * MINUTE, noon + 40 * MINUTE, 5).map((m) => m.say)).toEqual([
			'12:00',
			'12:10',
			'12:20',
			'12:30',
			'12:40'
		]);
	});
	test('counts long spans in days', () => {
		const days = ticks(noon - 30 * DAY, noon, 5).map((m) => new Date(m.at).getHours());
		expect(days.length).toBeGreaterThan(2);
		expect(new Set(days)).toEqual(new Set([0]));
	});
});

describe('a line', () => {
	test('lifts where nothing was measured, and a value on its own is a dot', () => {
		expect(path([1, 2, null, 4], x, y)).toBe('M0 99L10 98M30 96h.01');
		expect(path([null, null], x, y)).toBe('');
	});
	test('has an area under each of its runs', () => {
		expect(area([1, 2, null, 4], x, y, 100)).toBe('M0 100L0 99L10 98L10 100Z');
	});
});

test('runs are first and last index', () => {
	expect(runs([0, 1, 1, 0, 1], (v) => v === 1)).toEqual([
		[1, 2],
		[4, 4]
	]);
});
