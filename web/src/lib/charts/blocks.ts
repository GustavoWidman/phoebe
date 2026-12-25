/** The shapes of a strip of checks: runs of grid steps gathered into blocks one can tell apart. */
import { passing, type Values } from '#lib/derive/grid.ts';
import type { Ms } from '#lib/wire/model.ts';

/** a day in half hours */
const BLOCKS = 48;

/** one path to each state, 10 units to a step of `step` ms and 100 to the height */
export function blocks(
	values: Values,
	step: Ms
): { ok: string; warn: string; bad: string; none: string } {
	const out = { ok: '', warn: '', bad: '', none: '' };
	const size = Math.max(1, Math.round(values.length / BLOCKS));
	const width = size * 10 * 0.82;
	const well = passing(size * step);
	// counted from the newest, so that the last block is a whole one
	for (let end = values.length; end > 0; end -= size) {
		const part = values.slice(Math.max(0, end - size), end).filter((v) => v !== null);
		const x = (end - size) * 10;
		const box = (top: number) =>
			`M${x} ${top}h${width.toFixed(1)}V${100 - top}h-${width.toFixed(1)}Z`;
		if (!part.length) out.none += box(47);
		else {
			const share = part.reduce((sum, v) => sum + v, 0) / part.length;
			if (share < 0.5) out.bad += box(0);
			else if (share < well) out.warn += box(8);
			else out.ok += box(26);
		}
	}
	return out;
}
