/**
 * Which lines the log screen shows, as a value, as the page's own query string, so that a
 * search can be bookmarked, sent and gone back to, and as the query of the log routes.
 */
import type { Span } from '#lib/data/http.ts';
import type { Level, Ms } from '#lib/wire/model.ts';

export const LEVELS: Level[] = ['error', 'warn', 'info', 'debug'];

/** names wanted, or, each marked with a leading `!`, names left out */
export type Pick = string[];

export interface Filter {
	machine: Pick;
	unit: Pick;
	/** the least severe level shown; null shows every level */
	level: Level | null;
	q: string;
	/** the newest moment shown; null is the present, followed live */
	until: Ms | null;
}

export const ALL: Filter = {
	machine: [],
	unit: [],
	level: null,
	q: '',
	until: null
};

const list = (text: string | null): Pick => (text ? text.split(',').filter(Boolean) : []);

/** the search an address holds; the moment is the whole app's, and not the search's */
export function read(q: URLSearchParams): Filter {
	const level = q.get('level') as Level | null;
	return {
		machine: list(q.get('machine')),
		unit: list(q.get('unit')),
		level: level && LEVELS.includes(level) ? level : null,
		q: q.get('q') ?? '',
		until: null
	};
}

export function params(f: Filter): Record<string, string | null> {
	return {
		machine: f.machine.join(',') || null,
		unit: f.unit.join(',') || null,
		level: f.level,
		q: f.q.trim() || null,
		to: f.until === null ? null : String(Math.round(f.until))
	};
}

export function search(f: Filter): string {
	const q = new URLSearchParams();
	for (const [k, v] of Object.entries(params(f))) if (v) q.set(k, v);
	return q.toString();
}

/** the page that shows `f` */
export const logsHref = (f: Partial<Filter>) => {
	const q = search({ ...ALL, ...f });
	return q ? `/logs?${q}` : '/logs';
};

export const pageUrl = (f: Filter, before: string | null, limit: number) => {
	const q = new URLSearchParams(search(f));
	if (before) q.set('before', before);
	q.set('limit', String(limit));
	return `/api/logs?${q}`;
};

export const tailUrl = (f: Filter, after: string | null) => {
	const q = new URLSearchParams(search({ ...f, until: null }));
	if (after) q.set('after', after);
	return `/api/logs/tail?${q}`;
};

export const volumeUrl = (f: Filter, over: Span) => {
	const q = new URLSearchParams(search({ ...f, until: null }));
	if (typeof over === 'string') q.set('range', over);
	else {
		q.set('from', String(Math.round(over.from)));
		q.set('to', String(Math.round(over.to)));
	}
	return `/api/logs/volume?${q}`;
};

/** the lines written from `from` on, the oldest of them first to be answered */
export const laterUrl = (f: Filter, from: Ms, limit: number) => {
	const q = new URLSearchParams(search({ ...f, until: null }));
	q.set('from', String(Math.round(from)));
	q.set('order', 'oldest');
	q.set('limit', String(limit));
	return `/api/logs?${q}`;
};

export const aroundUrl = (line: { id: string; machine: string; unit: string }, n: number) =>
	`/api/logs/around?${new URLSearchParams({
		id: line.id,
		machine: line.machine,
		unit: line.unit,
		n: String(n)
	})}`;

/** whether `name` is wanted, left out, or neither, by `pick` */
export const picked = (pick: Pick, name: string): 'in' | 'out' | null =>
	pick.includes(name) ? 'in' : pick.includes(`!${name}`) ? 'out' : null;

/** `pick` with `name` wanted, left out, or no longer named */
export function choose(pick: Pick, name: string, how: 'in' | 'out' | null): Pick {
	const rest = pick.filter((p) => p !== name && p !== `!${name}`);
	return how === null ? rest : [...rest, how === 'in' ? name : `!${name}`];
}

export const narrowed = (f: Filter) =>
	!!(f.machine.length || f.unit.length || f.level || f.q.trim());

/**
 * What the search looks for in a line's text, to mark it there: its words and phrases, without
 * the ones that must not appear. The server reads the same grammar (`src/web/query.rs`).
 */
export function marks(q: string): RegExp | null {
	const parts: string[] = [];
	const re = /(-?)(?:"([^"]*)"?|\/((?:\\.|[^/\\])+)\/|(\S+))/g;
	for (const m of q.matchAll(re)) {
		if (m[1]) continue;
		if (m[3]) {
			try {
				new RegExp(m[3]);
				parts.push(`(?:${m[3]})`);
			} catch {}
			continue;
		}
		const text = m[2] ?? m[4];
		if (text) parts.push(text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
	}
	if (!parts.length) return null;
	try {
		return new RegExp(parts.join('|'), 'gi');
	} catch {
		return null;
	}
}

/** `text` cut where `marks` match, each piece with whether it does */
export function cut(text: string, marks: RegExp | null): { text: string; hit: boolean }[] {
	if (!marks) return [{ text, hit: false }];
	const out: { text: string; hit: boolean }[] = [];
	let at = 0;
	marks.lastIndex = 0;
	for (const m of text.matchAll(marks)) {
		if (!m[0]) break;
		if (m.index > at) out.push({ text: text.slice(at, m.index), hit: false });
		out.push({ text: m[0], hit: true });
		at = m.index + m[0].length;
		if (out.length > 60) break;
	}
	if (at < text.length) out.push({ text: text.slice(at), hit: false });
	return out;
}
