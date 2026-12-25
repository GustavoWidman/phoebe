import { expect, test } from 'vitest';
import type { LogVolume } from '#lib/wire/model.ts';
import { bars } from './bars.ts';

const volume = (other: number[], error = other.map(() => 0)): LogVolume => ({
	from: 0,
	step_ms: 1,
	error,
	warn: other.map(() => 0),
	other
});
const count = (path: string) => path.split('Z').length - 1;

test('a bar for each step that has lines, and one for each that has errors', () => {
	const b = bars(volume([5, 0, 9], [0, 0, 1]), null);
	expect([count(b.other), count(b.warn), count(b.error)]).toEqual([2, 0, 1]);
});

test('one burst does not flatten the rest', () => {
	const usual = Array.from({ length: 60 }, () => 100);
	expect(bars(volume([...usual, 90_000]), null).max).toBeLessThan(300);
	expect(bars(volume([40, 80, 100]), null).max).toBeGreaterThanOrEqual(100);
});

test('with only errors asked for, they are the bars', () => {
	const b = bars(volume([0, 0], [3, 4]), 'error');
	expect([b.other, count(b.error)]).toEqual(['', 2]);
});
