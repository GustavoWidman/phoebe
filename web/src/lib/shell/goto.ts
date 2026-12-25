/**
 * What one can go to by name: a screen, a machine, a service, something that happened, a
 * unit's log, or a time as one would say it.
 */
import { DAY, HOUR, MINUTE } from '#lib/derive/format.ts';
import type { Health } from '#lib/derive/status.ts';
import type { IconName } from '#lib/ui/Icon.svelte';
import type { Ms } from '#lib/wire/model.ts';

export interface Place {
	key: string;
	group: string;
	say: string;
	/** said beside it, and found by it too */
	note?: string;
	mark: Health | 'note' | IconName;
	go: () => void;
	/** offered only to a search: there are too many to list */
	quiet?: boolean;
}

/** how many of a group a search shows, and how many of it stand there before one */
const FOUND = 6;
const LISTED = 24;

/** `places` that have every word of `q`, the group with the best of them first */
export function find(places: readonly Place[], q: string): Place[] {
	const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
	const groups = new Map<string, { best: number; places: { place: Place; rank: number }[] }>();
	for (const place of places) {
		if (!words.length && place.quiet) continue;
		const say = place.say.toLowerCase();
		const text = `${say} ${place.note?.toLowerCase() ?? ''}`;
		if (!words.every((w) => text.includes(w))) continue;
		const rank = !words.length ? 0 : say === words[0] ? 0 : say.startsWith(words[0]) ? 1 : 2;
		const group = groups.get(place.group) ?? { best: 9, places: [] };
		group.best = Math.min(group.best, rank);
		group.places.push({ place, rank });
		groups.set(place.group, group);
	}
	const most = words.length ? FOUND : LISTED;
	return [...groups.values()]
		.sort((a, b) => a.best - b.best)
		.flatMap((g) => g.places.sort((a, b) => a.rank - b.rank).slice(0, most))
		.map(({ place }) => place);
}

const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const UNITS: Record<string, number> = { m: MINUTE, min: MINUTE, h: HOUR, d: DAY };

/** the moment `q` names, in the past: `3:12`, `yesterday 22:40`, `tue 9:00`, `40m`, `2h ago` */
export function timeIn(q: string, now: Ms): Ms | null {
	q = q.trim().toLowerCase();
	const before = /^-?\s*(\d+(?:\.\d+)?)\s*(m|min|h|d)(?:\s*ago)?$/.exec(q);
	if (before) return now - Number(before[1]) * UNITS[before[2]];
	const at =
		/^(?:(yesterday|today|sun|mon|tue|wed|thu|fri|sat)[a-z]*\s+)?(\d{1,2}):(\d{2})(?::(\d{2}))?$/.exec(
			q
		);
	if (!at || +at[2] > 23 || +at[3] > 59) return null;
	const day = new Date(now);
	day.setHours(+at[2], +at[3], +(at[4] ?? 0), 0);
	const back = (days: number) => day.setDate(day.getDate() - days);
	if (at[1] === 'yesterday') back(1);
	else if (at[1] && at[1] !== 'today') {
		back((day.getDay() - DAYS.indexOf(at[1]) + 7) % 7);
		if (+day > now) back(7);
	} else if (+day > now) back(1);
	return +day;
}
