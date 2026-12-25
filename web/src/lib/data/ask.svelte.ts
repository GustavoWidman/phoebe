/**
 * Answers a screen asks for, kept for a while under their URL. A screen shows the answer it has
 * at once and the newer one when it comes, so going back, or switching a range and back, waits
 * for nothing.
 */
import { ParseError, type Parser } from '#lib/wire/parse.ts';
import { Refused, get } from './http.ts';
import { settle } from './same.ts';

interface Kept {
	value: unknown;
	at: number;
}

const KEEP = 60;
/** an answer this young needs no asking again */
const FRESH = 15_000;
const RETRY = 10_000;
const kept = new Map<string, Kept>();
const asking = new Map<string, Promise<unknown>>();

function keep(url: string, value: unknown) {
	kept.delete(url);
	kept.set(url, { value, at: Date.now() });
	if (kept.size > KEEP) kept.delete(kept.keys().next().value!);
}

function fetched<T>(url: string, parse: Parser<T>): Promise<T> {
	const same = asking.get(url) as Promise<T> | undefined;
	if (same) return same;
	const answer = get(url, parse)
		.then((v) => {
			const value = settle((kept.get(url)?.value as T) ?? v, v);
			keep(url, value);
			return value;
		})
		.finally(() => asking.delete(url));
	asking.set(url, answer);
	return answer;
}

/** forgets every answer: they were for a session that is over */
export const drop = () => kept.clear();

/** how long an answer may take before a screen says it is waiting */
const SLOW = 350;

export class Ask<T> {
	value = $state.raw<T | null>(null);
	/** why the last asking failed, while it is what the screen should say */
	failed = $state.raw<string | null>(null);
	/** it failed because there is no such thing, which asking again does not change */
	missing = $state(false);
	/** the answer is taking long enough to mention */
	slow = $state(false);
	/** `value` answers an earlier question, shown until the one asked is answered */
	behind = $state(false);

	#again = $state(0);

	/**
	 * Asks for `url()`, and again when it changes or every `every()` ms while the page shows.
	 * `like(a, b)`: whether the answer to `a` may stand in until `b` is answered.
	 */
	constructor(
		url: () => string | null,
		parse: Parser<T>,
		{
			every = () => 0,
			like = () => false
		}: { every?: () => number; like?: (prev: string, next: string) => boolean } = {}
	) {
		/** the question `value` answers; the effect must not read `value` itself, which it sets */
		let shown: string | null = null;
		let asked = 0;
		const show = (value: T | null, of: string | null) => {
			this.value = value;
			shown = of;
		};

		$effect(() => {
			const u = url();
			const period = every();
			const now = this.#again !== asked;
			asked = this.#again;
			if (!u) {
				show(null, null);
				this.failed = null;
				this.behind = false;
				return;
			}
			let gone = false;
			let retry: ReturnType<typeof setTimeout> | undefined;
			const had = kept.get(u);
			if (had) show(had.value as T, u);
			else if (shown && shown !== u && !like(shown, u)) show(null, null);
			this.behind = shown !== null && shown !== u;
			this.failed = null;
			this.missing = false;

			const ask = () => {
				clearTimeout(retry);
				const slow = setTimeout(() => (this.slow = !gone), SLOW);
				fetched(u, parse)
					.then(
						(value) => {
							if (gone) return;
							show(value, u);
							this.behind = false;
							this.failed = null;
						},
						(e) => {
							if (gone) return;
							if (e instanceof ParseError) console.warn(`phoebe: ${e.message}`);
							// an answer at hand outlives one that failed to replace it
							if (shown !== u) {
								show(null, null);
								this.behind = false;
								this.failed = e instanceof Refused ? e.message : 'No node answered';
								this.missing = e instanceof Refused && e.status === 404;
							}
							if (!(e instanceof Refused) || e.status >= 500) retry = setTimeout(ask, RETRY);
						}
					)
					.finally(() => {
						clearTimeout(slow);
						if (!gone) this.slow = false;
					});
			};
			if (now || !had || Date.now() - had.at > Math.min(period || FRESH, FRESH)) ask();
			const timer = period ? setInterval(() => document.hidden || ask(), period) : undefined;
			const onShow = () => {
				const last = kept.get(u);
				if (!document.hidden && period && (!last || Date.now() - last.at > period)) ask();
			};
			document.addEventListener('visibilitychange', onShow);
			return () => {
				gone = true;
				this.slow = false;
				clearInterval(timer);
				clearTimeout(retry);
				document.removeEventListener('visibilitychange', onShow);
			};
		});
	}

	/** there is an answer, or none to wait for */
	settled = $derived(this.value !== null || this.failed !== null);

	/** asks now, whatever is kept, without waiting for the next try */
	again = () => void this.#again++;
}
