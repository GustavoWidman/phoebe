/**
 * Values that lie on one grid of moments: the first at `from`, one more every `step_ms`. Each
 * stands for the step that ends at its moment.
 */
import { runs } from '#lib/charts/scale.ts';
import type { Ms } from '#lib/wire/model.ts';

export interface Grid {
	from: Ms;
	step_ms: number;
}
export type Values = readonly (number | null)[];

export const indexAt = (grid: Grid, at: Ms) => Math.round((at - grid.from) / grid.step_ms);
export const timeAt = (grid: Grid, index: number): Ms => grid.from + index * grid.step_ms;

/** the step measured nearest to `at`; one may go unmeasured without the rest going with it */
export function nearest(grid: Grid, values: Values, at: Ms): number | null {
	const i = indexAt(grid, at);
	return [i, i - 1, i + 1].find((i) => (values[i] ?? null) !== null) ?? null;
}

/** the value there */
export function at(grid: Grid, values: Values, at: Ms): number | null {
	const i = nearest(grid, values, at);
	return i === null ? null : values[i];
}

/** the least and the most between two moments */
export function extent(grid: Grid, values: Values, from: Ms, to: Ms): [number, number] | null {
	let min = Infinity;
	let max = -Infinity;
	const end = Math.min(values.length - 1, indexAt(grid, to));
	for (let i = Math.max(0, indexAt(grid, from)); i <= end; i++) {
		const v = values[i];
		if (v === null) continue;
		if (v < min) min = v;
		if (v > max) max = v;
	}
	return max === -Infinity ? null : [min, max];
}

/** what nearly all the values between two moments stay under, whatever a few of them reach */
export function usual(grid: Grid, values: Values, from: Ms, to: Ms): number | null {
	const known = values
		.slice(Math.max(0, indexAt(grid, from)), Math.max(0, indexAt(grid, to) + 1))
		.filter((v) => v !== null)
		.sort((a, b) => a - b);
	return known[Math.ceil(known.length * 0.985) - 1] ?? null;
}

/** the stretches of time whose values `are` so */
export const spans = (grid: Grid, values: Values, are: (v: number | null) => boolean): [Ms, Ms][] =>
	runs(values, are).map(([a, b]) => [timeAt(grid, a - 1), timeAt(grid, b)]);
