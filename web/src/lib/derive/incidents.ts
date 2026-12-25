/**
 * Alerts as the incidents they were. One machine going down fires a dozen rules within minutes:
 * its services cannot be reached, its heartbeats stop. Those are one thing that happened, led
 * by the alert that explains the others.
 */
import type { Alert, Ms } from '#lib/wire/model.ts';
import { sameDay } from './format.ts';
import { alertTitle, endOf, isFiring } from './status.ts';

export interface Incident {
	/** the alert that explains the rest */
	lead: Alert;
	/** the others, oldest first */
	rest: Alert[];
	from: Ms;
	/** null while any of it fires */
	to: Ms | null;
}

/** alerts on one machine this close together belong together */
const NEAR = 10 * 60_000;

/** the lower, the more it explains */
const CAUSE: Record<string, number> = { MachineDown: 0, UnitFailed: 1, NodeUnhealthy: 2 };
const cause = (a: Alert) => CAUSE[a.rule] ?? 9;

/** `alerts` as incidents, those that still fire first, then newest first */
export function incidents(alerts: readonly Alert[], now: Ms): Incident[] {
	const groups: { machine: string | null; from: Ms; to: Ms; alerts: Alert[] }[] = [];
	for (const a of [...alerts].sort((x, y) => x.starts_at - y.starts_at)) {
		const machine = a.machine;
		const group =
			machine === null
				? undefined
				: groups.findLast((g) => g.machine === machine && a.starts_at - g.to <= near(g, a));
		if (group) {
			group.alerts.push(a);
			group.to = Math.max(group.to, endOf(a, now));
		} else groups.push({ machine, from: a.starts_at, to: endOf(a, now), alerts: [a] });
	}
	return groups
		.map(({ from, to, alerts }) => {
			const lead = alerts.reduce((best, a) => (cause(a) < cause(best) ? a : best));
			return {
				lead,
				rest: alerts.filter((a) => a !== lead),
				from,
				to: alerts.some(isFiring) ? null : to
			};
		})
		.sort((a, b) => Number(b.to === null) - Number(a.to === null) || b.from - a.from);
}

/**
 * How long after a group ends an alert may still start and belong to it. An alert that began
 * near the group's start is part of it; one that only happens to overlap a long, unrelated
 * alert is not.
 */
const near = (g: { from: Ms; to: Ms; alerts: Alert[] }, a: Alert) => {
	const last = g.alerts.at(-1)!;
	const close =
		a.starts_at - last.starts_at <= NEAR ||
		(g.alerts.some((x) => x.rule === 'MachineDown') && a.starts_at <= g.to);
	return close ? NEAR : -Infinity;
};

/**
 * What went wrong again and again within one day, together: `list`, newest first, as the runs of
 * a day that say the same.
 */
export function repeats(list: readonly Incident[]): Incident[][] {
	const out: Incident[][] = [];
	const said = (i: Incident) => `${alertTitle(i.lead)} ${i.lead.machine}`;
	for (const incident of list) {
		const same = out.findLast(
			([first]) => sameDay(first.from, incident.from) && said(first) === said(incident)
		);
		if (same) same.push(incident);
		else out.push([incident]);
	}
	return out;
}
