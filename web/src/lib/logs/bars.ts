/**
 * The shapes of the histogram: a bar for each step, 10 units wide on a height of 100. Errors
 * have a strip of their own under the rest, on a scale of their own, since a handful of them
 * among thousands of lines would not show, or not show how many.
 */
import { step } from '#lib/charts/scale.ts';
import type { Level, LogVolume } from '#lib/wire/model.ts';

export interface Bars {
	other: string;
	warn: string;
	error: string;
	/** what a full bar stands for */
	max: number;
}

const WIDTH = 8.2;
/** where the bars stand; the errors' strip lies under it */
const BASE = 76;
const STRIP = 20;

/** the value that all but a few of the `values` stay under */
const most = (values: readonly number[]) => {
	const sorted = [...values].sort((a, b) => a - b);
	const usual = sorted[Math.floor(sorted.length * 0.93)] ?? 0;
	const top = sorted.at(-1) ?? 0;
	return top <= usual * 2.5 ? top : usual * 1.25;
};

export function bars(v: LogVolume, level: Level | null): Bars {
	const all = v.other.map((n, i) => n + v.warn[i] + v.error[i]);
	const only = level === 'error';
	const by = step(Math.max(1, most(all)), 2);
	const max = Math.max(1, Math.ceil(most(all) / by) * by);
	const errors = Math.max(8, ...v.error);
	const base = only ? 100 : BASE;
	const bar = (i: number, height: number, from: number) =>
		`M${i * 10} ${from}v${(-height).toFixed(1)}h${WIDTH}V${from}Z`;
	const out: Bars = { other: '', warn: '', error: '', max };
	all.forEach((total, i) => {
		const share = (n: number) => Math.max(1.5, Math.min(1, n / max) * base);
		if (only) {
			if (total) out.error += bar(i, share(total), 100);
			return;
		}
		if (total) out.other += bar(i, share(total), base);
		if (level === 'warn' && v.warn[i]) out.warn += bar(i, share(v.warn[i]), base);
		if (v.error[i]) out.error += bar(i, 5 + (v.error[i] / errors) * (STRIP - 5), 100);
	});
	return out;
}
