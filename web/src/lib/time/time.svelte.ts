/**
 * The time every screen shares. A window, usually the last day up to now, is what every chart
 * spans; the moment is where in it the reader is, usually now. Moving either moves the dials,
 * the states, the charts and the logs together. A change glides, so that the eye can follow
 * where it went.
 */
import { clock } from '#lib/data/clock.svelte.ts';
import { DAY, HOUR, MINUTE } from '#lib/derive/format.ts';
import type { Ms } from '#lib/wire/model.ts';

export const LENGTHS = {
	'1h': HOUR,
	'6h': 6 * HOUR,
	'24h': DAY,
	'7d': 7 * DAY,
	'30d': 30 * DAY
} as const;
export type Length = keyof typeof LENGTHS;
export const HOME: Length = '24h';
const SHORTEST = 5 * MINUTE;
const LONGEST = 30 * DAY;

/** this close to now is now */
const NEAR = 2000;
const GLIDE = 380;

/** what is on screen: the moment, and the first and last of the window */
export interface Shown {
	at: Ms;
	from: Ms;
	to: Ms;
}

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));

class Time {
	/** the moment asked for; null is now, which moves on */
	#at = $state<Ms | null>(null);
	#len = $state<number>(LENGTHS[HOME]);
	/** where the window ends; null is now */
	#end = $state<Ms | null>(null);

	/**
	 * Now, for a window that ends there: it moves a thousandth of the window at a time, which is
	 * less than a pixel or about one, so that charts do not draw again every second.
	 */
	#edge = $derived.by(() => {
		const by = Math.max(1000, this.#len / 1000);
		return Math.floor(clock.now / by) * by;
	});
	/**
	 * Where the window ends, unless that is still to come: a device whose clock is ahead learns
	 * the time from the fleet after it opened a link to the past.
	 */
	#ended = $derived(this.#end !== null && this.#end < this.#edge ? this.#end : null);
	#aim: Shown = $derived.by(() => {
		const to = this.#ended ?? this.#edge;
		return { at: this.#at ?? to, from: to - this.#len, to };
	});
	/** the way from where a change found the window to where it takes it, 0 to 1 */
	#way = $state(1);
	#left: Shown | null = null;
	#frame = 0;

	shown: Shown = $derived.by(() => {
		const way = this.#way;
		const left = this.#left;
		const aim = this.#aim;
		if (way === 1 || !left) return aim;
		const mix = (a: number, b: number) => a + (b - a) * way;
		return {
			at: mix(left.at, aim.at),
			from: mix(left.from, aim.from),
			to: mix(left.to, aim.to)
		};
	});

	/** the window asked for, whatever is still gliding: what there is to ask the server about */
	window = $derived({ from: this.#aim.from, to: this.#aim.to, live: this.#ended === null });
	/** the length by name, unless the reader zoomed to one of their own */
	length: Length | null = $derived(
		(Object.keys(LENGTHS) as Length[]).find((k) => LENGTHS[k] === this.#len) ?? null
	);
	/** the moment in the past the reader is at, or null for now */
	past = $derived(this.#at);
	/** the moment, now included */
	moment = $derived(this.#at ?? clock.now);

	/** where the pointer rests on any chart, as every chart shows it */
	hover = $state<Ms | null>(null);
	/** the reader holds the playhead or marks out a span */
	held = $state(false);
	marked = $state.raw<{ from: Ms; to: Ms } | null>(null);

	#glide() {
		cancelAnimationFrame(this.#frame);
		if (calm.matches) {
			this.#way = 1;
			return;
		}
		let began: number | null = null;
		const step = (at: number) => {
			began ??= at;
			const t = Math.min(1, (at - began) / GLIDE);
			this.#way = t === 1 ? 1 : 1 - (1 - t) ** 3.2;
			if (t < 1) this.#frame = requestAnimationFrame(step);
		};
		this.#frame = requestAnimationFrame(step);
	}

	#go({ at = this.#at, len = this.#len, end = this.#end }, smooth = true) {
		const now = clock.now;
		const left = this.shown;
		len = clamp(len, SHORTEST, LONGEST);
		if (end !== null && end >= now - len * 0.004) end = null;
		const to = end ?? now;
		if (at !== null) at = at >= now - NEAR ? null : clamp(at, to - len, to);
		if (at === this.#at && len === this.#len && end === this.#end) return;
		this.#left = left;
		this.#way = smooth ? 0 : 1;
		this.#at = at;
		this.#len = len;
		this.#end = end;
		if (smooth) this.#glide();
	}

	/** the time as it stands; calling what it returns goes back to it */
	keep(): () => void {
		const kept = { at: this.#at, len: this.#len, end: this.#end };
		return () => this.#go(kept, false);
	}

	/** back to now, over a window that has a name */
	now = () => this.#go({ at: null, end: null, len: this.length ? this.#len : LENGTHS[HOME] });

	/** to a moment, which the window comes to include */
	to = (at: Ms, smooth = true) => {
		const { from, to } = this.#aim;
		if (at >= from && at <= to) return this.#go({ at }, smooth);
		const long = Object.values(LENGTHS).find((l) => clock.now - at < l * 0.98);
		if (long) this.#go({ at, len: long, end: null }, smooth);
		else this.#go({ at, end: at + this.#len / 2 }, smooth);
	};

	/** follows the pointer: no glide, and the right edge of a live window is now */
	drag(at: Ms) {
		const { from, to } = this.#aim;
		const live = this.#ended === null && (to - at) / (to - from) < 0.012;
		this.#go({ at: live ? null : clamp(at, from, to) }, false);
	}

	/** a window of a named length that keeps the moment in it */
	over(length: Length, smooth = true) {
		const len = LENGTHS[length];
		const at = this.#at;
		this.#go({ len, end: at !== null && at < clock.now - len ? at + len / 2 : null }, smooth);
	}

	/** a window over exactly this span; the moment moves to its end if it was outside */
	span(from: Ms, to: Ms, smooth = true) {
		if (to - from < SHORTEST) {
			const middle = (from + to) / 2;
			from = middle - SHORTEST / 2;
			to = middle + SHORTEST / 2;
		}
		to = Math.min(to, clock.now);
		const at = this.#at;
		const inside = at !== null && at >= from && at <= to;
		const live = to >= clock.now - (to - from) * 0.01;
		this.#go({ len: to - from, end: live ? null : to, at: inside ? at : live ? null : to }, smooth);
	}

	/** the window `by` times as long, with `at` where it was on screen */
	zoom(by: number, at: Ms) {
		const { from, to } = this.#aim;
		const len = clamp((to - from) * by, SHORTEST, LONGEST);
		const start = at - ((at - from) / (to - from)) * len;
		this.span(start, start + len, false);
	}

	pan(by: Ms) {
		const { from, to } = this.#aim;
		const end = Math.min(clock.now, to + by);
		this.span(end - (to - from), end, false);
	}
}

export const time = new Time();
