/**
 * The lines one filter shows, newest first: pages of `/api/logs` going back, and on top of them
 * what `/api/logs/tail` brings or, at a moment in the past, the lines written after it. They are
 * joined so that nothing is missing or shown twice. Lines that arrive while the reader is down
 * the list are held back, so what they read stays where it is. The last filter's lines stay until
 * the new one is answered, or fails to be.
 */
import { clock } from '#lib/data/clock.svelte.ts';
import { get, Refused } from '#lib/data/http.ts';
import { stream } from '#lib/data/stream.ts';
import { ParseError, parseLogEvent, parseLogPage } from '#lib/wire/parse.ts';
import type { LogEvent, LogLine, LogPage, Ms } from '#lib/wire/model.ts';
import { laterUrl, pageUrl, search, tailUrl, type Filter } from './filter.ts';

export type Status =
	/** the first page of a filter is on its way */
	| 'asking'
	/** there may be older lines to ask for */
	| 'more'
	/** an older page is on its way */
	| 'searching'
	/** nothing older is left */
	| 'end'
	| 'failed';

const PAGE = 200;
/** a list this long is cut back to its newest page while the reader is at the top of it */
const LONG = 4000;
const RETRY = 5000;
/** how long a search may take before the screen says it is on */
const SLOW = 350;

export class Feed {
	lines = $state.raw<LogLine[]>([]);
	/** what arrived while the reader was elsewhere in the list, newest first */
	held = $state.raw<LogLine[]>([]);
	status = $state<Status>('asking');
	/** why the last page failed */
	why = $state<string | null>(null);
	/** the server cannot read the filter, however often it is asked */
	refused = $state(false);
	/** how far back the lines go */
	searchedTo = $state<Ms | null>(null);
	/** the first page takes long enough to mention */
	slow = $state(false);
	/** the filter `lines` answer, which trails the one asked for */
	answers = $state.raw<Filter | null>(null);
	/** the tail is open */
	live = $state(false);
	/** whether there are lines after the newest on the list, for one that ends in the past */
	after = $state<'none' | 'more' | 'asking'>('none');
	/** how far ahead of the filter's moment was looked */
	#ahead: Ms = 0;

	#ids = new Set<string>();
	#before: string | null = null;
	#abort: AbortController | null = null;
	#close: (() => void) | null = null;
	#wait: ReturnType<typeof setTimeout> | undefined;
	#reading = false;
	/** older lines wanted: at least this many on the list */
	#wanted = 0;

	constructor(
		filter: () => Filter | null,
		{
			tail = () => true,
			page = PAGE,
			later = 0
		}: {
			tail?: () => boolean;
			page?: number;
			/** how many lines written after the filter's moment to start with */
			later?: number;
		} = {}
	) {
		this.page = page;
		this.later = later;
		$effect(() => {
			const f = filter();
			const follow = tail();
			if (!f) return;
			this.#start(f, follow && f.until === null);
			return () => this.#stop();
		});
	}
	private page: number;
	private later: number;

	#stop() {
		clearTimeout(this.#wait);
		this.#abort?.abort();
		this.#close?.();
		this.#close = null;
		this.live = false;
	}

	#start(f: Filter, tail: boolean) {
		this.#stop();
		const abort = (this.#abort = new AbortController());
		this.status = 'asking';
		this.slow = false;
		this.#wait = setTimeout(() => (this.slow = this.status === 'asking'), SLOW);
		this.why = null;
		this.refused = false;
		// how far back the last filter's lines go says nothing of this one's
		this.#before = null;
		this.#wanted = Math.min(this.page, 80);
		const ask = () => {
			const back = get(pageUrl(f, null, this.page), parseLogPage, abort.signal);
			const on =
				f.until !== null && this.later
					? get(laterUrl(f, f.until, this.later), parseLogPage, abort.signal)
					: null;
			Promise.all([back, on]).then(
				([page, after]) => {
					if (abort.signal.aborted) return;
					this.#ids = new Set(page.lines.map((l) => l.id));
					this.lines = after ? [...this.#unseen(after.lines), ...page.lines] : page.lines;
					this.#ahead = after?.searched_to ?? f.until ?? 0;
					this.after = f.until === null ? 'none' : this.#further();
					this.held = [];
					this.answers = f;
					this.slow = false;
					this.#took(page, f, abort);
					if (tail) this.#follow(f, abort);
				},
				(e) => {
					if (abort.signal.aborted) return;
					this.#failed(e, ask, abort);
					// the last filter's lines would pass for this one's
					this.lines = [];
					this.held = [];
					this.answers = null;
				}
			);
		};
		ask();
	}

	/** says why there was no answer and asks again in a while, unless it would be refused again */
	#failed(e: unknown, again: () => void, abort: AbortController) {
		if (e instanceof ParseError) console.warn(`phoebe: ${e.message}`);
		this.why = e instanceof Refused ? e.message : 'No node answered';
		this.status = 'failed';
		this.slow = false;
		this.refused = e instanceof Refused && e.status < 500;
		if (!this.refused) setTimeout(() => abort.signal.aborted || again(), RETRY);
	}

	/** what a page says about the pages after it */
	#took(page: LogPage, f: Filter, abort: AbortController) {
		this.#before = page.before ?? null;
		this.searchedTo = page.searched_to;
		if (!this.#before) this.status = 'end';
		else if (this.lines.length < this.#wanted) this.#older(f, abort);
		else this.status = 'more';
	}

	#older(f: Filter, abort: AbortController) {
		// one that failed says so until it is answered
		if (this.status !== 'failed') this.status = 'searching';
		get(pageUrl(f, this.#before, this.page), parseLogPage, abort.signal).then(
			(page) => {
				if (abort.signal.aborted) return;
				this.lines = [...this.lines, ...this.#unseen(page.lines)];
				this.#took(page, f, abort);
			},
			(e) => abort.signal.aborted || this.#failed(e, () => this.#older(f, abort), abort)
		);
	}

	/** the reader nears the end of the list */
	older = () => {
		if (this.status !== 'more' || !this.answers || !this.#abort) return;
		this.#wanted = this.lines.length + Math.min(this.page, 80);
		this.#older(this.answers, this.#abort);
	};

	/** the lines after those on the list; a long quiet time takes more than one page to cross */
	newer = async () => {
		const abort = this.#abort;
		if (this.after !== 'more' || !this.answers || !abort) return;
		this.after = 'asking';
		try {
			for (let got: LogLine[] = []; !got.length && this.#further() === 'more';) {
				const page = await get(
					laterUrl(this.answers, this.#ahead, this.page),
					parseLogPage,
					abort.signal
				);
				if (abort.signal.aborted) return;
				got = this.#unseen(page.lines);
				this.lines = [...got, ...this.lines];
				// a moment with more lines than a page is as far as this gets
				this.#ahead = page.searched_to > this.#ahead ? page.searched_to : Infinity;
			}
			this.after = this.#further();
		} catch {
			if (!abort.signal.aborted) this.after = 'more';
		}
	};

	/** the server looks a little past now, for clocks that run ahead, once nothing is left */
	#further = () => (this.#ahead < clock.now ? 'more' : 'none');

	#unseen(lines: LogLine[]) {
		return lines.filter((l) => !this.#ids.has(l.id) && this.#ids.add(l.id));
	}

	#follow(f: Filter, abort: AbortController) {
		// not from a line past now, of a machine whose clock runs ahead: nothing missed comes after it
		const past = (l: LogLine) => l.at <= clock.now;
		const newest = () => (this.held.find(past) ?? this.lines.find(past))?.id ?? null;
		this.#close = stream<LogEvent>(() => tailUrl(f, newest()), {
			parse: parseLogEvent,
			events: (events) => {
				const got = this.#unseen(
					events.flatMap((e) => (e.kind === 'lines' ? e.lines : []))
				).reverse();
				if (!got.length) return;
				if (this.#reading) this.held = [...got, ...this.held];
				else {
					this.lines = [...got, ...this.lines];
					if (this.lines.length > LONG && this.status !== 'searching') this.#trim(f, abort);
				}
			},
			open: (open) => (this.live = open)
		});
	}

	/** starts the list over from its newest page, whose lines are already on it */
	#trim(f: Filter, abort: AbortController) {
		get(pageUrl(f, null, this.page), parseLogPage, abort.signal).then(
			(page) => {
				if (abort.signal.aborted || this.#reading) return;
				const at = page.lines[0] ? this.lines.findIndex((l) => l.id === page.lines[0].id) : -1;
				this.lines = [...this.lines.slice(0, Math.max(0, at)), ...page.lines];
				this.#ids = new Set(this.lines.map((l) => l.id));
				this.#took(page, f, abort);
			},
			() => {}
		);
	}

	/** whether the reader is down the list, where new lines would move what they read */
	reading(yes: boolean) {
		this.#reading = yes;
		if (!yes) this.release();
	}

	release() {
		if (!this.held.length) return;
		this.lines = [...this.held, ...this.lines];
		this.held = [];
	}
}

/** whether two filters ask for the same lines */
export const same = (a: Filter | null, b: Filter | null) =>
	a === b || (!!a && !!b && search(a) === search(b));
