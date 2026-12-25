/**
 * The geometry of a chart: where its axis ends, the moments it names, and the paths its lines
 * draw. Every line of an answer lies on one grid of moments, so a position across the chart is
 * a place on that grid.
 */
import {
	DAY,
	HOUR,
	MINUTE,
	day,
	hm,
	latency,
	load,
	pct,
	rate,
	temp,
	type Quantity
} from '#lib/derive/format.ts';
import type { Ms } from '#lib/wire/model.ts';

/** what a chart measures */
export type Metric = 'cpu' | 'mem' | 'swap' | 'disk' | 'load' | 'net' | 'io' | 'temp' | 'latency';

type Values = readonly (number | null)[];

/** a value of `metric` in words */
export const spell: Record<Metric, (v: number | null) => Quantity> = {
	cpu: pct,
	mem: pct,
	swap: pct,
	disk: pct,
	load,
	net: rate,
	io: rate,
	temp,
	latency
};

/** a step of 1, 2 or 5 times a power of ten that takes `max` in at most `parts` of them */
export function step(max: number, parts: number): number {
	const raw = max / parts;
	const power = 10 ** Math.floor(Math.log10(raw));
	const of = [1, 2, 5, 10].find((m) => m * power >= raw * 0.999) ?? 10;
	return of * power;
}

/** the least a chart spans, so that noise near zero does not look like a storm */
const FLOOR: Partial<Record<Metric, number>> = { load: 1, net: 10_000, io: 10_000, latency: 5 };

/**
 * Where the axis of a metric ends, from zero. A fraction runs to 100 %, whatever it reaches, so
 * that one chart can be told from another at a glance; the rest end at the first round value
 * above what they reach.
 */
export function reach(metric: Metric, most: number): number {
	switch (metric) {
		case 'cpu':
		case 'mem':
		case 'swap':
		case 'disk':
			return Math.max(1, most);
		case 'temp':
			return Math.max(100, most);
	}
	const by = step(Math.max(most * 1.04, FLOOR[metric] ?? 1), 2);
	return Math.max(1, Math.ceil((most * 1.02) / by)) * by;
}

const STEPS = [
	5 * MINUTE,
	10 * MINUTE,
	15 * MINUTE,
	30 * MINUTE,
	HOUR,
	2 * HOUR,
	3 * HOUR,
	6 * HOUR,
	12 * HOUR,
	DAY,
	2 * DAY,
	7 * DAY,
	14 * DAY
];

/** round local moments between two others, at most `most` of them, each as its axis names it */
export function ticks(from: Ms, to: Ms, most: number): { at: Ms; say: string }[] {
	const by = STEPS.find((s) => (to - from) / s <= most) ?? (to - from) / most;
	const midnight = new Date(from).setHours(0, 0, 0, 0);
	const out: { at: Ms; say: string }[] = [];
	if (by >= DAY) {
		// counted in calendar days, which are not all 24 hours long
		const days = Math.round(by / DAY);
		for (let i = 0; ; i++) {
			const at = new Date(midnight);
			at.setDate(at.getDate() + i * days);
			if (+at > to) return out;
			if (+at >= from) out.push({ at: +at, say: day(+at) });
		}
	}
	for (let at = midnight; at <= to; at += by) {
		if (at < from) continue;
		const starts = new Date(at).getHours() === 0 && new Date(at).getMinutes() === 0;
		out.push({ at, say: starts ? day(at) : hm(at) });
	}
	return out;
}

const n = (v: number) => (Math.round(v * 10) / 10).toString();

/**
 * A line through `values`, lifted where nothing was measured; a value on its own is a dot. `x`
 * and `y` place a grid index and a value.
 */
export function path(values: Values, x: (i: number) => number, y: (v: number) => number): string {
	let d = '';
	for (let i = 0; i < values.length; i++) {
		const v = values[i];
		if (v === null) continue;
		const starts = i === 0 || values[i - 1] === null;
		d += `${starts ? 'M' : 'L'}${n(x(i))} ${n(y(v))}`;
		if (starts && (values[i + 1] ?? null) === null) d += 'h.01';
	}
	return d;
}

/** the area between the line and `base` */
export function area(
	values: Values,
	x: (i: number) => number,
	y: (v: number) => number,
	base: number
): string {
	let d = '';
	for (const [a, b] of runs(values, (v) => v !== null)) {
		if (a === b) continue;
		d += `M${n(x(a))} ${n(base)}`;
		for (let i = a; i <= b; i++) d += `L${n(x(i))} ${n(y(values[i]!))}`;
		d += `L${n(x(b))} ${n(base)}Z`;
	}
	return d;
}

/** the runs of `values` that `are`, as first and last index */
export function runs<T>(values: readonly T[], are: (v: T) => boolean): [number, number][] {
	const out: [number, number][] = [];
	let a = -1;
	for (let i = 0; i <= values.length; i++) {
		const yes = i < values.length && are(values[i]);
		if (yes && a < 0) a = i;
		if (!yes && a >= 0) {
			out.push([a, i - 1]);
			a = -1;
		}
	}
	return out;
}
