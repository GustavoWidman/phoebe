/**
 * Server-sent events read through `fetch` rather than `EventSource`, so a request carries the
 * session like any other. A stream opens again, after a growing wait, whenever it ends, fails
 * or goes quiet: the server sends something at least every 15 seconds, so silence means the
 * connection died without a word, as it does when a phone wakes. One the server refuses, or
 * that says its session ended, waits for the app to sign in again.
 */
import { lookForNewer } from '#lib/newer.ts';
import { ParseError } from '#lib/wire/parse.ts';

// the session's module reaches for the page's history and storage, which a test of `split` has
// none of
const access = () => import('#lib/auth/access.ts');

/** the `data` of the complete messages at the start of `text`, and what is left of it */
export function split(text: string): { messages: string[]; rest: string } {
	const parts = text.replace(/\r\n?/g, '\n').split('\n\n');
	const rest = parts.pop()!;
	const messages: string[] = [];
	for (const part of parts) {
		const data: string[] = [];
		for (const line of part.split('\n')) {
			if (line.startsWith('data:')) data.push(line.slice(5).replace(/^ /, ''));
			else if (line === 'data') data.push('');
		}
		if (data.length) messages.push(data.join('\n'));
	}
	return { messages, rest };
}

const DELAYS = [250, 1000, 2000, 5000, 10_000];
/** silence this long means the connection is dead */
const QUIET = 40_000;
/** a page hidden this long gives up its stream; a glance at another tab does not */
const GRACE = 30_000;

export interface Listener<T extends { kind: string }> {
	/** reads one message; throws a ParseError for one off the contract */
	parse(data: string): T;
	events(events: T[]): void;
	/** whether the stream is open */
	open(open: boolean): void;
}

/** reads `url()` until the returned function is called; `url` is asked again at every opening */
export function stream<T extends { kind: string }>(url: () => string, on: Listener<T>): () => void {
	let abort: AbortController | null = null;
	let stopped = false;
	let failures = 0;
	let wake: (() => void) | null = null;
	let heard = Date.now();
	let hiding: ReturnType<typeof setTimeout> | undefined;

	/** resolves after `ms`, or as soon as the page shows; while it is hidden, only then */
	const pause = (ms: number) =>
		new Promise<void>((ok) => {
			const timer = document.hidden ? undefined : setTimeout(ok, ms);
			wake = () => (clearTimeout(timer), ok());
		});
	const onVisibility = () => {
		clearTimeout(hiding);
		if (document.hidden) {
			hiding = setTimeout(() => abort?.abort(), GRACE);
			return;
		}
		// a phone suspends the page and its connection with it, and tells neither
		if (Date.now() - heard > QUIET / 2) abort?.abort();
		failures = 0;
		wake?.();
	};
	const onOnline = () => ((failures = 0), wake?.());
	const watchdog = setInterval(() => {
		if (!document.hidden && Date.now() - heard > QUIET) abort?.abort();
	}, 5000);
	document.addEventListener('visibilitychange', onVisibility);
	addEventListener('online', onOnline);

	/** reads messages until the stream ends; true if it ended because the session did */
	async function read(body: ReadableStream<Uint8Array>) {
		const reader = body.getReader();
		const text = new TextDecoder();
		let rest = '';
		for (;;) {
			const { done, value } = await reader.read();
			if (done) return false;
			heard = Date.now();
			const got = split(rest + text.decode(value, { stream: true }));
			rest = got.rest;
			const events: T[] = [];
			let expired = false;
			for (const m of got.messages) {
				try {
					const e = on.parse(m);
					if (e.kind === 'expired') expired = true;
					else events.push(e);
				} catch (e) {
					if (!(e instanceof ParseError)) throw e;
					console.warn(`phoebe: dropped a message: ${e.message}`);
					lookForNewer();
				}
			}
			if (events.length) on.events(events);
			if (expired) return true;
		}
	}

	(async () => {
		while (!stopped) {
			if (document.hidden) await pause(0);
			if (stopped) return;
			abort = new AbortController();
			heard = Date.now();
			let ended = false;
			try {
				const res = await (await access()).signed(url(), { signal: abort.signal });
				if (res.ok && res.body) {
					failures = 0;
					heard = Date.now();
					on.open(true);
					ended = await read(res.body);
				} else {
					ended = res.status === 401;
					await res.body?.cancel();
				}
			} catch (e) {
				if (!abort.signal.aborted && !(e instanceof TypeError)) console.warn('phoebe:', e);
			}
			if (stopped) return;
			on.open(false);
			if (ended) {
				abort.abort();
				await (await access()).refused();
				failures = 0;
				continue;
			}
			const delay = DELAYS[Math.min(failures++, DELAYS.length - 1)] * (0.75 + Math.random() * 0.5);
			await pause(delay);
		}
	})();

	return () => {
		stopped = true;
		abort?.abort();
		wake?.();
		clearInterval(watchdog);
		clearTimeout(hiding);
		document.removeEventListener('visibilitychange', onVisibility);
		removeEventListener('online', onOnline);
	};
}
