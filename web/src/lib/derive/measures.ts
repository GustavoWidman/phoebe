/**
 * What is measured on a machine: how each measure is named, written and drawn on a dial, and
 * from where on it is worth a look. One table, so that a dial, a chart and a table cell agree.
 */
import type { Machine, Vitals } from '#lib/wire/model.ts';
import { load, pct, rate, temp, type Quantity } from './format.ts';
import type { Health } from './status.ts';

export type Of = Pick<Machine, 'hardware'> | null;

export interface Measure {
	label: string;
	read: (v: Vitals) => number | null;
	write: (v: number | null) => Quantity;
	/** what a full turn of its dial stands for; null for one that has no most */
	full: ((of: Of) => number) | null;
	/** from where on it is worth a look, and from where on it is in trouble */
	limits: ((of: Of) => [warn: number, bad: number]) | null;
}

export const cores = (of: Of) => of?.hardware?.cores ?? 1;
const whole = () => 1;

export const MEASURES = {
	cpu: { label: 'CPU', read: (v) => v.cpu, write: pct, full: whole, limits: null },
	mem: {
		label: 'Memory',
		read: (v) => v.mem,
		write: pct,
		full: whole,
		limits: () => [0.92, 0.97]
	},
	// at 90% phoebe's own rule pages (nix/modules/config.nix)
	disk: {
		label: 'Disk',
		read: (v) => v.disk,
		write: pct,
		full: whole,
		limits: () => [0.85, 0.9]
	},
	// a load of one a core is a machine with nothing to spare, which stands at half a turn
	load: {
		label: 'Load',
		read: (v) => v.load1,
		write: load,
		full: (of) => 2 * cores(of),
		limits: (of) => [1.5 * cores(of), 4 * cores(of)]
	},
	swap: { label: 'Swap', read: (v) => v.swap, write: pct, full: whole, limits: null },
	temp: {
		label: 'Heat',
		read: (v) => v.temp,
		write: temp,
		full: () => 110,
		limits: () => [88, 97]
	},
	rx: { label: 'In', read: (v) => v.rx, write: rate, full: null, limits: null },
	tx: { label: 'Out', read: (v) => v.tx, write: rate, full: null, limits: null },
	read: { label: 'Read', read: (v) => v.read, write: rate, full: null, limits: null },
	write: { label: 'Write', read: (v) => v.write, write: rate, full: null, limits: null }
} satisfies Record<string, Measure>;
export type MeasureName = keyof typeof MEASURES;

/** what one lane of a machine shows: a measure, or two of a kind on one axis */
export const LANES = {
	cpu: 'CPU',
	mem: 'Memory',
	disk: 'Disk',
	load: 'Load',
	swap: 'Swap',
	temp: 'Heat',
	net: 'Network',
	io: 'Disk traffic'
} as const;
export type LaneName = keyof typeof LANES;
/** the measures a lane draws; the second one dashed */
export const measuresOf = (lane: LaneName): MeasureName[] =>
	lane === 'net' ? ['rx', 'tx'] : lane === 'io' ? ['read', 'write'] : [lane];

export const measure = (name: MeasureName): Measure => MEASURES[name];

export function healthOf(name: MeasureName, value: number | null, of: Of): Health {
	const limits = measure(name).limits?.(of);
	if (value === null) return 'unknown';
	if (!limits) return 'ok';
	return value >= limits[1] ? 'bad' : value >= limits[0] ? 'warn' : 'ok';
}
