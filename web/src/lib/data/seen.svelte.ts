/**
 * How things stand at the moment on screen: now, from the stream, or earlier, from the history
 * of the window. The screens read this and do not mind which.
 */
import type { Health, Verdict } from '#lib/derive/status.ts';
import { evidence, machineVerdict, serviceVerdict } from '#lib/derive/status.ts';
import { machineStood, serviceStood, type Presence } from '#lib/derive/stood.ts';
import { dur } from '#lib/derive/format.ts';
import { time } from '#lib/time/time.svelte.ts';
import type { Machine, Ms, Service, Vitals } from '#lib/wire/model.ts';
import { clock } from './clock.svelte.ts';
import { fleet } from './fleet.svelte.ts';
import { history } from './history.svelte.ts';

export interface SeenMachine {
	kind: Presence | 'unknown';
	health: Health;
	since: Ms | null;
	/** `Up 46d`, `No answer for 4m`, `Resting for 8d` */
	say: string;
}

const PRESENCE = {
	up: { health: 'ok', say: 'Up' },
	down: { health: 'bad', say: 'No answer' },
	resting: { health: 'rest', say: 'Resting' },
	unknown: { health: 'unknown', say: 'Not known' }
} as const;

export const seen = {
	/** the moment, to the minute: for ages and dates */
	get minute(): Ms {
		return time.past ?? clock.minute;
	},

	vitals: (name: string): Vitals | null =>
		time.past === null ? fleet.vitals(name) : history.vitals(name, time.past),

	machine(m: Machine): SeenMachine {
		const past = time.past;
		const { kind, since } =
			past === null
				? { kind: m.state.kind, since: machineVerdict(m).since }
				: machineStood(m, history.trends, history.machine(m.name), past);
		const { health, say } = PRESENCE[kind];
		const at = kind === 'up' && past === null && m.state.kind === 'up' ? m.state.booted_at : since;
		const age = at === null ? '' : dur(Math.max(0, (past ?? clock.minute) - at));
		return {
			kind,
			health,
			since: at,
			say: !age ? say : kind === 'up' ? `${say} ${age}` : `${say} for ${age}`
		};
	},

	service(s: Service): Verdict & { latency: number | null } {
		const past = time.past;
		if (past === null) return { ...serviceVerdict(s), latency: fleet.latency(s) };
		const { health, latency, share } = serviceStood(s, history.trends, history.service(s), past);
		const say =
			share === null
				? 'Not measured then'
				: health === 'ok'
					? 'Up'
					: `${Math.round((1 - share) * 100)}% ${evidence(s).bad}`;
		return { health, say, since: null, latency };
	}
};
