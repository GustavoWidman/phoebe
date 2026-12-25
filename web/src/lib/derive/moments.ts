/**
 * What happened over a window, found in its data: alerts, machines that restarted or did not
 * answer, services that missed checks, bursts in the logs. The timeline marks them and steps
 * from one to the next, so the reader does not have to hunt for the interesting part.
 */
import { runs } from '#lib/charts/scale.ts';
import type { Alert, LogVolume, Machine, Ms, Service, Trends } from '#lib/wire/model.ts';
import { MINUTE, count, dur, number } from './format.ts';
import { passing, timeAt } from './grid.ts';
import { incidents } from './incidents.ts';
import { alertTitle, gravity, isFiring } from './status.ts';

export interface Moment {
	key: string;
	health: 'bad' | 'warn' | 'note';
	title: string;
	say: string;
	from: Ms;
	/** null while it goes on */
	to: Ms | null;
	machine: string | null;
	/** the services it is about, by name */
	services: string[];
	href: string;
}

/** joins runs closer than `gap` */
function joined(list: [number, number][], gap: number): [number, number][] {
	const out: [number, number][] = [];
	for (const run of list) {
		const last = out.at(-1);
		if (last && run[0] - last[1] <= gap) last[1] = run[1];
		else out.push([...run]);
	}
	return out;
}

const ranked = (values: readonly number[], rank: number) =>
	[...values].sort((a, b) => a - b)[Math.floor(values.length * rank)] ?? 0;

const machineHref = (name: string) => `/machines/${encodeURIComponent(name)}`;

export function moments(seen: {
	trends: Trends | null;
	alerts: readonly Alert[];
	volume: LogVolume | null;
	machines: readonly Machine[];
	services: readonly Service[];
}): Moment[] {
	const { trends, volume } = seen;
	const out: Moment[] = [];

	for (const { lead, rest, from, to } of incidents(seen.alerts, Date.now())) {
		const all = [lead, ...rest];
		const services = [...new Set(all.flatMap((a) => (a.service ? [a.service.name] : [])))];
		out.push({
			key: `alert ${lead.id} ${from}`,
			health: gravity(...all),
			title: alertTitle(lead),
			say: [
				rest.length ? `and ${count(rest.length, 'more alert')}` : '',
				to === null ? '' : `for ${dur(to - from)}`
			]
				.filter(Boolean)
				.join(', '),
			from,
			to,
			machine: lead.machine,
			services,
			href: `/alerts/${(all.find(isFiring) ?? lead).id}`
		});
	}
	const alerted = (from: Ms, to: Ms, machine: string, service?: string) =>
		out.some(
			(m) =>
				m.key.startsWith('alert') &&
				m.machine === machine &&
				(!service || m.services.includes(service)) &&
				m.from <= to + 5 * MINUTE &&
				(m.to ?? Infinity) >= from - 5 * MINUTE
		);

	if (trends) {
		const well = passing(trends.step_ms);
		const gap = Math.max(2, Math.round(trends.points / 48));
		const away = new Map<string, [Ms, Ms][]>();
		for (const m of seen.machines) {
			const up = trends.machines.find((t) => t.name === m.name)?.up;
			const booted = m.state.kind === 'up' ? m.state.booted_at : null;
			if (booted !== null && m.always_on && booted > trends.from)
				out.push({
					key: `boot ${m.name}`,
					health: 'note',
					title: `${m.name} restarted`,
					say: '',
					from: booted,
					to: booted,
					machine: m.name,
					services: [],
					href: machineHref(m.name)
				});
			// a machine that may be off says nothing by being off
			if (!up || !m.always_on) continue;
			// before its first reading nobody asked it
			const first = up.findIndex((v) => v !== null);
			if (first < 0) continue;
			for (const [a, b] of joined(
				runs(
					up.map((v, i) => i >= first && (v ?? 0) < 0.5),
					Boolean
				),
				1
			)) {
				const from = timeAt(trends, a - 1);
				const to = timeAt(trends, b);
				away.set(m.name, [...(away.get(m.name) ?? []), [from, to]]);
				if (alerted(from, to, m.name)) continue;
				out.push({
					key: `down ${m.name} ${from}`,
					health: 'bad',
					title: `${m.name} did not answer`,
					say: `for ${dur(to - from)}`,
					from,
					to,
					machine: m.name,
					services: [],
					href: machineHref(m.name)
				});
			}
		}
		for (const s of seen.services) {
			if (!s.probes.length) continue;
			const up = trends.services.find((t) => t.name === s.name && t.machine === s.machine)?.up;
			if (!up) continue;
			for (const [a, b] of joined(
				runs(up, (v) => v !== null && v < well),
				gap
			)) {
				const from = timeAt(trends, a - 1);
				const to = timeAt(trends, b);
				if (alerted(from, to, s.machine, s.name)) continue;
				if (away.get(s.machine)?.some(([x, y]) => x <= to && y >= from)) continue;
				const part = up.slice(a, b + 1).filter((v) => v !== null);
				const failed = 1 - part.reduce((sum, v) => sum + v, 0) / part.length;
				out.push({
					key: `checks ${s.machine}/${s.name} ${from}`,
					health: failed > 0.5 ? 'bad' : 'warn',
					title: `${s.name} missed checks`,
					say: `${Math.round(failed * 100)}% failed over ${dur(to - from)}`,
					from,
					to,
					machine: s.machine,
					services: [s.name],
					href: `${machineHref(s.machine)}/services/${encodeURIComponent(s.name)}`
				});
			}
		}
	}

	if (volume?.other.length) {
		const total = volume.other.map((v, i) => v + volume.warn[i] + volume.error[i]);
		const burst = (values: readonly number[], least: number, times: number, say: string) => {
			const usual = ranked(values, 0.5);
			// what comes round every hour is no news, however far it is above the rest
			const most = Math.max(usual * times, ranked(values, 0.9) * 1.5);
			for (const [a, b] of joined(
				runs(values, (v) => v >= least && v > most),
				1
			)) {
				const from = timeAt(volume, a);
				const to = timeAt(volume, b + 1);
				const lines = values.slice(a, b + 1).reduce((sum, v) => sum + v, 0);
				const errors = say === 'error';
				out.push({
					key: `${say} ${from}`,
					health: errors ? 'warn' : 'note',
					title: errors
						? `${count(lines, 'error')} logged`
						: `${number(lines)} log ${lines === 1 ? 'line' : 'lines'}`,
					say: `in ${dur(to - from)}, usually ${number(Math.round(usual * (b - a + 1)))}`,
					from,
					to,
					machine: null,
					services: [],
					href: `/logs${errors ? '?level=error' : ''}`
				});
			}
		};
		burst(total, 2000, 4, 'line');
		burst(volume.error, 10, 6, 'error');
	}
	return out.sort((a, b) => b.from - a.from);
}

/** where the playhead rests to look at one: just inside it, where it shows */
export const stopAt = (m: Moment, now: Ms): Ms =>
	Math.min(now, m.from + Math.min(((m.to ?? now) - m.from) / 2, 12 * MINUTE));

/** the moment before or after `at`, of `list`, which is newest first */
export function neighbour(list: readonly Moment[], at: Ms, now: Ms, by: -1 | 1): Moment | null {
	const slack = 30_000;
	return (
		(by < 0
			? list.find((m) => stopAt(m, now) < at - slack)
			: list.findLast((m) => stopAt(m, now) > at + slack)) ?? null
	);
}

/** what was going on at `at`, the gravest of it */
export function during(list: readonly Moment[], at: Ms): Moment | null {
	const rank = { bad: 0, warn: 1, note: 2 };
	return (
		list
			.filter((m) => m.from <= at && (m.to ?? Infinity) >= at)
			.sort((a, b) => rank[a.health] - rank[b.health])[0] ?? null
	);
}
