/**
 * An alert's timeline as the screen tells it: each node's pending, firing and resolved, folded
 * into one event per run of the same kind, and every notification sent.
 */
import type { Hostname, Ms, TimelineEntry } from '#lib/wire/model.ts';
import { and } from './format.ts';
import type { Health } from './status.ts';

export interface Event {
	at: Ms;
	/** the state it brought, null for one that changed nothing */
	health: Health | null;
	text: string;
}

const HEALTH = { pending: null, firing: 'bad', resolved: 'ok', notified: null } as const;

/** `oracle-1, then the 3 other nodes`, or `oracle-1, then lab` */
function spread(nodes: Hostname[], total: number): string {
	const [first, ...rest] = nodes;
	if (!rest.length) return first;
	if (nodes.length === total)
		return `${first}, then the ${rest.length} other node${rest.length === 1 ? '' : 's'}`;
	return `${first}, then ${and(rest)}`;
}

export function events(entries: TimelineEntry[], total: number): Event[] {
	const out: Event[] = [];
	type Run = { kind: 'pending' | 'firing' | 'resolved'; at: Ms; nodes: Hostname[] };
	let run = null as Run | null;
	const close = () => {
		if (!run) return;
		const text =
			run.kind === 'pending'
				? `Pending on ${spread(run.nodes, total)}`
				: run.kind === 'firing'
					? `Fires on ${spread(run.nodes, total)}`
					: run.nodes.length === total && total > 1
						? `Resolved on all ${total} nodes`
						: `Resolved on ${and(run.nodes)}`;
		out.push({ at: run.at, health: HEALTH[run.kind], text });
		run = null;
	};
	for (const e of entries) {
		if (e.kind === 'notified') {
			close();
			out.push({
				at: e.at,
				health: HEALTH.notified,
				text: e.resolved ? `Resolve notice sent by ${e.by}` : `Notification sent by ${e.by}`
			});
		} else if (run?.kind === e.kind) run.nodes.push(e.node);
		else {
			close();
			run = { kind: e.kind, at: e.at, nodes: [e.node] };
		}
	}
	close();
	return out;
}
