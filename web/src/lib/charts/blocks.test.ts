import { expect, test } from 'vitest';
import { blocks } from './blocks.ts';

const MINUTE = 60_000;
const count = (d: string) => (d.match(/M/g) ?? []).length;

test('a day of six minute steps reads as half hours, the last one whole', () => {
	const day = Array(240).fill(1);
	day.splice(235, 5, 0, 0, 0, 0, 0);
	day.splice(0, 5, null, null, null, null, null);
	day[100] = 0.8;
	// one check of twenty lost in six minutes, which is no block of its own
	day[60] = 0.95;
	const drawn = blocks(day, 6 * MINUTE);
	expect([drawn.ok, drawn.warn, drawn.bad, drawn.none].map(count)).toEqual([45, 1, 1, 1]);
	expect(drawn.bad.startsWith('M2350 ')).toBe(true);
});

test('few steps are a block each', () => {
	expect(count(blocks([1, 1, 1], MINUTE).ok)).toBe(3);
});
