import { expect, test } from 'vitest';
import { offsets, rowAt, slice } from './window.ts';

const heights = Array.from({ length: 1000 }, (_, i) => (i % 7 === 0 ? 56 : 40));
const rows = offsets(heights);

test('a row lies under the ones before it', () => {
	expect([...offsets([20, 30, 40])]).toEqual([0, 20, 50, 90]);
});

test('the row at a height is the one that covers it', () => {
	for (const i of [0, 1, 6, 7, 8, 500, 999]) {
		expect(rowAt(rows, rows[i])).toBe(i);
		expect(rowAt(rows, rows[i + 1] - 1)).toBe(i);
	}
	expect([rowAt(rows, 1e9), rowAt(rows, -5), rowAt(offsets([]), 10)]).toEqual([999, 0, 0]);
});

test('what is drawn and what is left out add up to the whole list, wherever it is scrolled', () => {
	const whole = rows[1000];
	for (let top = 0; top < whole; top += 333) {
		const s = slice(rows, top, 800, 20);
		const drawn = rows[s.end] - rows[s.first];
		expect(s.before + drawn + s.after).toBe(whole);
		expect(s.before).toBeLessThanOrEqual(top);
		expect(s.before + drawn).toBeGreaterThanOrEqual(Math.min(whole, top + 800));
	}
	expect(slice(offsets([]), 0, 800, 20)).toEqual({ first: 0, end: 0, before: 0, after: 0 });
});

test('a small scroll draws nothing new', () => {
	const at = (top: number) => slice(rows, top, 800, 20).first;
	expect(new Set([4010, 4030, 4050].map(at)).size).toBe(1);
});
