import { expect, test } from 'vitest';
import { blocks, missed } from './checks.ts';

const MINUTE = 60_000;
const step_ms = 6 * MINUTE;
/** the first step ends 6 minutes past a round half hour */
const from = 1000 * 30 * MINUTE + step_ms;
const day = (except: Record<number, number | null> = {}) =>
	Array.from({ length: 240 }, (_, i) => (i in except ? except[i] : 1));
const states = (values: (number | null)[], at = from) => blocks({ from: at, step_ms }, values);

test('a day reads as half hours, on the half hour', () => {
	const all = states(day());
	expect(all).toHaveLength(48);
	expect(all[0]).toEqual({ from: 0, to: 5, size: 5, health: 'ok' });
	// a window that begins and ends within one cuts the first and the last
	const cut = states(day(), from + 2 * step_ms);
	expect(cut).toHaveLength(49);
	expect([cut[0], cut[48]].map((b) => [b.from, b.to])).toEqual([
		[-2, 3],
		[238, 240]
	]);
});

test('checks lost count once they add up to a minute', () => {
	const of = (except: Record<number, number | null>) => states(day(except))[2].health;
	expect(of({ 10: 0.95 })).toBe('ok');
	expect(of({ 10: 0.8 })).toBe('warn');
	// one route of many that fails for a while
	expect(of({ 10: 0.9375, 11: 0.9375, 12: 0.9375 })).toBe('warn');
	expect(of({ 10: 0, 11: 0, 12: 0 })).toBe('bad');
	expect(of({ 10: null, 11: null, 12: null, 13: null, 14: null })).toBe('unknown');
});

test('they count wherever the half hours part them', () => {
	const all = states(day({ 13: 0.9375, 14: 0.9375, 15: 0.9375 }));
	expect(all.flatMap((b, i) => (b.health === 'warn' ? [i] : []))).toEqual([2, 3]);
});

test('a block keeps its color while the window moves on', () => {
	const values = day({ 120: 0.9, 121: 0.9, 200: 0.9, 201: 0.95 });
	const colored = (on: number) =>
		states([...values.slice(on), ...day().slice(0, on)], from + on * step_ms)
			.filter((b) => b.health !== 'ok')
			.map((b) => from + (on + b.from) * step_ms);
	const [first] = states(values).filter((b) => b.health !== 'ok');
	expect(first.from).toBe(120);
	for (let on = 0; on < 10; on++) expect(colored(on)).toEqual(colored(0));
});

test('every step of a failure counts, a stray loss near it does not', () => {
	const steps = (except: Record<number, number>) =>
		missed({ from, step_ms }, day(except)).flatMap((m, i) => (m ? [i] : []));
	expect(steps({ 7: 0.95, 9: 0.2 })).toEqual([9]);
	expect(steps(Object.fromEntries([5, 6, 7, 8, 9, 10, 11].map((i) => [i, 0.9375])))).toEqual([
		5, 6, 7, 8, 9, 10, 11
	]);
	// a path that loses one in a hundred all day
	expect(missed({ from, step_ms }, Array(240).fill(0.99))).not.toContain(true);
});

test('an hour tells of the same losses as a day', () => {
	// one route of sixteen fails for the last 20 minutes, a minute and a quarter of checks
	const hour = Array.from({ length: 240 }, (_, i) => (i >= 160 ? 0.9375 : 1));
	const counted = missed({ from, step_ms: MINUTE / 4 }, hour);
	expect(counted.indexOf(true)).toBe(160);
	expect(counted.slice(160)).not.toContain(false);
	expect(missed({ from, step_ms }, day({ 237: 0.9375, 238: 0.9375, 239: 0.9375 }))).toContain(true);
	// a single lost check in the hour
	expect(
		missed(
			{ from, step_ms: MINUTE / 4 },
			hour.map((_, i) => (i === 100 ? 0 : 1))
		)
	).not.toContain(true);
});
