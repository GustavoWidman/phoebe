/**
 * The fleet as this device last saw it, how far its time was ahead of the device's, and the last
 * day, kept so that the app opens on them at once and the server only has to correct them. They are read before the first paint, which
 * localStorage allows and IndexedDB does not, and leave the device with the session.
 */
import { SCHEMA, num, parseSnapshot, parseTrends, type Parser } from '#lib/wire/parse.ts';
import type { Snapshot, Trends } from '#lib/wire/model.ts';

const KEPT = { fleet: parseSnapshot, skew: num, trends: parseTrends } satisfies Record<
	string,
	Parser<unknown>
>;
type Kept = { fleet: Snapshot; skew: number; trends: Trends };
const key = (what: keyof Kept) => `phoebe-${what}`;

export function recall<K extends keyof Kept>(what: K): Kept[K] | null {
	try {
		const kept = JSON.parse(localStorage.getItem(key(what)) ?? 'null');
		if (kept?.schema !== SCHEMA) return null;
		return KEPT[what](kept.value, `remembered ${what}`) as Kept[K];
	} catch {
		return null;
	}
}

export function remember<K extends keyof Kept>(what: K, value: Kept[K]) {
	try {
		localStorage.setItem(key(what), JSON.stringify({ schema: SCHEMA, value }));
	} catch {}
}

export function forget() {
	try {
		for (const what of Object.keys(KEPT)) localStorage.removeItem(key(what as keyof Kept));
	} catch {}
}
