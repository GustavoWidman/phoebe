/**
 * How a service's checks went over a window. The strip on every screen, what happened and how a
 * service stood at a moment all read them here, so that they agree on what is worth a look.
 */
import type { Grid, Values } from './grid.ts';

/** a window reads as about this many blocks: a day as half hours */
const BLOCKS = 48;
const sizeOf = (values: Values) => Math.max(1, Math.round(values.length / BLOCKS));

/**
 * How many steps apart losses still add up: half an hour, or a block where that is longer, so that
 * an hour's window and a day's tell the same story.
 */
export const reach = ({ step_ms }: Grid, values: Values) =>
	Math.min(values.length, Math.max(sizeOf(values), Math.round((30 * 60_000) / step_ms)));

/**
 * How much of a stretch of `length` ms has to fail to count: a minute of it, since one probe
 * lost on a busy path says nothing about the service behind it. Over a long one such losses add
 * up too, so there it takes 3%.
 */
const enough = (length: number) => Math.min(length / 2, Math.max(60_000, length * 0.03));

/**
 * Whether each step of `values`, the share of its checks that passed, failed some that count:
 * they add up to enough by themselves, or with those around them within reach.
 */
export function missed(grid: Grid, values: Values): boolean[] {
	const size = reach(grid, values);
	// shares are rounded, and so is what they add up to
	const most = (enough(size * grid.step_ms) / grid.step_ms) * 0.999;
	const failed = values.map((v) => 1 - (v ?? 1));
	let out = values.map(() => false);
	if (failed.every((v) => v === 0)) return out;
	// the shortest stretch first, so that a stray loss does not count as part of a failure nearby
	for (let length = 1; length <= size; length++) {
		const next = [...out];
		let sum = 0;
		let counted = 0;
		for (let end = 0; end < values.length; end++) {
			sum += failed[end];
			counted += Number(out[end]);
			const a = end - length + 1;
			if (a < 0) continue;
			if (!counted && sum > most) for (let i = a; i <= end; i++) next[i] = failed[i] > 0;
			sum -= failed[a];
			counted -= Number(out[a]);
		}
		out = next;
	}
	return out;
}

export interface Block {
	/** its first step on the grid, which lies before the grid where the window cuts into it */
	from: number;
	/** the step after its last one yet */
	to: number;
	/** how many steps a whole one has */
	size: number;
	health: 'ok' | 'warn' | 'bad' | 'unknown';
}

/**
 * The steps of `values` in blocks one can tell apart. They begin on round times, so that each
 * keeps its place and its color while the window moves on.
 */
export function blocks(grid: Grid, values: Values): Block[] {
	const size = sizeOf(values);
	const counts = missed(grid, values);
	// a value stands for the step that ends at its moment
	const cut = (Math.round(grid.from / grid.step_ms) - 1) % size;
	const out: Block[] = [];
	for (let from = 0 - cut; from < values.length; from += size) {
		const first = Math.max(0, from);
		const to = Math.min(values.length, from + size);
		const part = values.slice(first, to).filter((v) => v !== null);
		const failed = part.reduce((sum, v) => sum + 1 - v, 0);
		out.push({
			from,
			to,
			size,
			health: !part.length
				? 'unknown'
				: failed > part.length / 2
					? 'bad'
					: counts.slice(first, to).includes(true)
						? 'warn'
						: 'ok'
		});
	}
	return out;
}
