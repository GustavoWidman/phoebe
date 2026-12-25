/**
 * The time on screen, in the address, so that a link shows its reader the same moment. The
 * range is left out while it is the usual one, and all of it while the app follows now.
 */
import { clock } from '#lib/data/clock.svelte.ts';
import { DAY } from '#lib/derive/format.ts';
import type { Ms } from '#lib/wire/model.ts';
import { HOME, LENGTHS, time, type Length } from './time.svelte.ts';

const seconds = (at: Ms) => String(Math.round(at / 1000));

/** the time on screen as query parameters; null leaves the address */
export function told(): Record<'at' | 'range' | 'from' | 'until', string | null> {
	const { from, to, live } = time.window;
	return {
		at: time.past === null ? null : seconds(time.past),
		range: live && time.length && time.length !== HOME ? time.length : null,
		from: live && time.length ? null : seconds(from),
		until: live ? null : seconds(to)
	};
}

/** takes the time an address tells; one that tells none leaves the time as it is */
export function take(q: URLSearchParams) {
	const read = (name: string) => {
		const n = Number(q.get(name));
		return n > 0 ? Math.min(n * 1000, clock.now) : null;
	};
	const range = q.get('range');
	const from = read('from');
	const at = read('at');
	if (from !== null && from > clock.now - 90 * DAY)
		time.span(from, read('until') ?? clock.now, false);
	else if (range && range in LENGTHS) time.over(range as Length, false);
	if (at !== null) time.to(at, false);
}
