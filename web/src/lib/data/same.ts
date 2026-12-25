/**
 * Keeps the object a screen already shows when what arrives says the same thing, so that only
 * what changed is drawn again.
 */

export function equal(a: unknown, b: unknown): boolean {
	if (Object.is(a, b)) return true;
	if (typeof a !== 'object' || typeof b !== 'object' || !a || !b) return false;
	if (Array.isArray(a) || Array.isArray(b)) {
		if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
		return a.every((x, i) => equal(x, b[i]));
	}
	const ka = Object.keys(a);
	if (ka.length !== Object.keys(b).length) return false;
	return ka.every(
		(k) => k in b && equal((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k])
	);
}

/** `next`, or `prev` when it says the same */
export const settle = <T>(prev: T, next: T): T => (equal(prev, next) ? prev : next);

/** `next`, with each item that equals the one of its key in `prev` left as the object it was */
export function settleList<T>(prev: readonly T[], next: readonly T[], key: (item: T) => string) {
	const had = new Map(prev.map((item) => [key(item), item]));
	let same = prev.length === next.length;
	const out = next.map((item, i) => {
		const old = had.get(key(item));
		const kept = old !== undefined && equal(old, item) ? old : item;
		if (kept !== prev[i]) same = false;
		return kept;
	});
	return same ? (prev as T[]) : out;
}

/** `prev` with each of `changed` in the place of the item of its key; one of no such key goes last */
export function patch<T>(prev: readonly T[], changed: readonly T[], key: (item: T) => string) {
	if (!changed.length) return prev as T[];
	const by = new Map(changed.map((item) => [key(item), item]));
	const out = prev.map((item) => {
		const next = by.get(key(item));
		by.delete(key(item));
		return next === undefined ? item : settle(item, next);
	});
	return [...out, ...by.values()];
}
