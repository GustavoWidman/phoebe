/** From one thing that happened to the next: what the arrows by the clock and `[` `]` do. */
import { clock } from '#lib/data/clock.svelte.ts';
import { history } from '#lib/data/history.svelte.ts';
import { during, neighbour, stopAt, type Moment } from '#lib/derive/moments.ts';
import { time } from './time.svelte.ts';

/** the one before or after the moment shown; none until all are known, or one could come between */
const next = (by: -1 | 1) =>
	history.told ? neighbour(history.moments, time.past ?? clock.minute, clock.minute, by) : null;

export const steps = {
	get earlier() {
		return next(-1);
	},
	get later() {
		return time.past === null ? null : next(1);
	},
	/** what was going on at the moment shown */
	get here() {
		return time.past === null ? null : during(history.moments, time.past);
	}
};

export const visit = (m: Moment | null) => m && time.to(stopAt(m, clock.minute));
