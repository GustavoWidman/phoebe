/**
 * How the app writes times, durations and quantities: one function per kind of value, so a
 * number reads the same on every screen. A value that is not known is an en dash everywhere.
 */
import type { Ms } from '#lib/wire/model.ts';

export const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;

export const NONE = '–';

const format = (options: Intl.DateTimeFormatOptions, locale = 'en-GB') =>
	new Intl.DateTimeFormat(locale, options);
const clock = format({ hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });
const seconds = format({
	hour: '2-digit',
	minute: '2-digit',
	second: '2-digit',
	hourCycle: 'h23'
});
const weekday = format({ weekday: 'short', day: 'numeric', month: 'short' });
const dayMonth = format({ day: 'numeric', month: 'short' });
const key = format({ year: 'numeric', month: '2-digit', day: '2-digit' }, 'en-CA');

/** 15:42 */
export const hm = (t: Ms) => clock.format(t);
/** 15:42:07 */
export const hms = (t: Ms) => seconds.format(t);
/** 24 Nov */
export const day = (t: Ms) => dayMonth.format(t);
/** Tue 24 Nov */
export const date = (t: Ms) => weekday.format(t).replace(',', '');
/** 2026-11-24, the same for every moment of one day */
export const dayKey = (t: Ms) => key.format(t);
export const sameDay = (a: Ms, b: Ms) => dayKey(a) === dayKey(b);

/** Today, Yesterday or Tue 24 Nov: what heads a day's entries */
export function dayName(t: Ms, now: Ms): string {
	if (sameDay(t, now)) return 'Today';
	if (sameDay(t, now - DAY)) return 'Yesterday';
	return date(t);
}

/** 15:42 today, `yesterday 15:42`, `Tue 24 Nov 15:42` before that */
export function when(t: Ms, now: Ms): string {
	if (sameDay(t, now)) return hm(t);
	if (sameDay(t, now - DAY)) return `yesterday ${hm(t)}`;
	return `${date(t)} ${hm(t)}`;
}

/** a span as two moments, with the day once when both are on it: `24 Nov 09:10 – 11:40` */
export function span(from: Ms, to: Ms, now: Ms): string {
	const lead = (t: Ms) => (sameDay(t, now) ? hm(t) : `${day(t)} ${hm(t)}`);
	return `${lead(from)} – ${sameDay(from, to) ? hm(to) : lead(to)}`;
}

/** `<1m`, 43m, 2h 13m, 23d 4h: two units at most, and no unit that is zero */
export function dur(ms: number): string {
	const m = Math.floor(Math.max(0, ms) / MINUTE);
	if (m < 1) return '<1m';
	if (m < 60) return `${m}m`;
	const h = Math.floor(m / 60);
	const two = (a: string, b: number, unit: string) => (b ? `${a} ${b}${unit}` : a);
	if (h < 24) return two(`${h}h`, m % 60, 'm');
	return two(`${Math.floor(h / 24)}d`, h % 24, 'h');
}

/** how long ago, in one unit: now, 5m, 3h, 12d */
export function ago(ms: number): string {
	if (ms < MINUTE) return 'now';
	if (ms < HOUR) return `${Math.floor(ms / MINUTE)}m`;
	if (ms < 2 * DAY) return `${Math.floor(ms / HOUR)}h`;
	return `${Math.floor(ms / DAY)}d`;
}

/**
 * A number and its unit apart, so a screen can set the unit smaller and a number can grow a
 * digit without moving it.
 */
export type Quantity = [value: string, unit: string];
export const say = ([value, unit]: Quantity) =>
	unit === '%' || unit === '°' || !unit ? value + unit : `${value} ${unit}`;

/** at most three digits, with a decimal only below ten */
const three = (v: number) => (v < 9.95 ? v.toFixed(1) : String(Math.round(v)));

export const pct = (v: number | null): Quantity =>
	v === null ? [NONE, ''] : [String(Math.round(v * 100)), '%'];

export const latency = (ms: number | null): Quantity => {
	if (ms === null) return [NONE, ''];
	return ms >= 1000 ? [three(ms / 1000), 's'] : [three(ms), 'ms'];
};

/** bytes per second, in steps of a thousand */
export function rate(v: number | null): Quantity {
	if (v === null) return [NONE, ''];
	const units = ['B/s', 'kB/s', 'MB/s', 'GB/s'];
	let i = 0;
	while (v >= 999.5 && i < units.length - 1) {
		v /= 1000;
		i++;
	}
	return [i ? three(v) : String(Math.round(v)), units[i]];
}

/** a size, in steps of 1024, the way memory and disks are sold */
export function size(bytes: number | null): Quantity {
	if (bytes === null) return [NONE, ''];
	const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
	let i = 0;
	while (bytes >= 1000 && i < units.length - 1) {
		bytes /= 1024;
		i++;
	}
	return [i ? three(bytes) : String(bytes), units[i]];
}

export const load = (v: number | null): Quantity =>
	v === null ? [NONE, ''] : [v < 9.995 ? v.toFixed(2) : v.toFixed(1), ''];

export const temp = (v: number | null): Quantity =>
	v === null ? [NONE, ''] : [String(Math.round(v)), '°'];

/** 1,284 */
export const number = (n: number) => n.toLocaleString('en-US');

/** `n thing`, or `n things` */
export const count = (n: number, one: string, many = `${one}s`) =>
	`${number(n)} ${n === 1 ? one : many}`;

/** a, b and c */
export function and(items: readonly string[]): string {
	if (items.length < 2) return items.join('');
	return `${items.slice(0, -1).join(', ')} and ${items.at(-1)}`;
}

/** a sentence, capitalized unless it starts with an identifier, which keeps its spelling */
export const sentence = (s: string) =>
	`${/^[a-z]+\s/.test(s) ? s.charAt(0).toUpperCase() + s.slice(1) : s}`.replace(/\.?$/, '.');
