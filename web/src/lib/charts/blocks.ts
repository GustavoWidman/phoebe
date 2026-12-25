/** The shapes of a strip of checks, one path to each state. */
import { blocks, type Block } from '#lib/derive/checks.ts';
import type { Grid, Values } from '#lib/derive/grid.ts';

/** how far below the top of the strip a block of each state begins, of 100 */
const TOP: Record<Block['health'], number> = { bad: 0, warn: 8, ok: 26, unknown: 47 };

/** 10 units to a step of the grid and 100 to the height; a block still filling up is as wide as it is long */
export function strip(grid: Grid, values: Values): Record<Block['health'], string> {
	const out = { ok: '', warn: '', bad: '', unknown: '' };
	for (const { from, to, size, health } of blocks(grid, values)) {
		const width = Math.min((to - from) * 10, size * 8.2).toFixed(1);
		const top = TOP[health];
		out[health] += `M${from * 10} ${top}h${width}V${100 - top}h-${width}Z`;
	}
	return out;
}
