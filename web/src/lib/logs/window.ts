/**
 * Which rows of a long list to draw. How tall each row is follows from its text, so where one
 * lies is a sum rather than a measurement, and a list scrolls the same with a hundred rows as
 * with fifty thousand.
 */

/** where each row starts, and, last, where the list ends */
export type Offsets = Float64Array;

export function offsets(heights: Iterable<number> & { length: number }): Offsets {
	const out = new Float64Array(heights.length + 1);
	let at = 0;
	let i = 0;
	for (const h of heights) {
		at += h;
		out[++i] = at;
	}
	return out;
}

/** the row at `y` down the list */
export function rowAt(rows: Offsets, y: number): number {
	let first = 0;
	let last = Math.max(0, rows.length - 2);
	while (first < last) {
		const middle = (first + last + 1) >> 1;
		if (rows[middle] <= y) first = middle;
		else last = middle - 1;
	}
	return first;
}

export interface Slice {
	/** the first row drawn, and one past the last */
	first: number;
	end: number;
	/** the height the rows not drawn would take, above and below */
	before: number;
	after: number;
}

/**
 * The rows between `top` and `top + height`, with `over` more on each side. It moves in steps,
 * so most scrolling draws nothing new.
 */
export function slice(rows: Offsets, top: number, height: number, over: number): Slice {
	const count = rows.length - 1;
	const by = Math.max(2, 2 * Math.round(over / 4));
	const first = Math.max(0, Math.floor((rowAt(rows, top) - over) / by) * by);
	const end = Math.min(count, Math.ceil((rowAt(rows, top + height) + 1 + over) / by) * by);
	return { first, end, before: rows[first], after: rows[count] - rows[end] };
}
