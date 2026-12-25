/**
 * What the window on screen held: every machine's measures and every service's checks on one
 * grid of moments, the alerts and how much was logged. It is what the dials, the states and the
 * timeline read when the reader is at another moment than now, so moving the moment asks the
 * server nothing.
 */
import { moments, type Moment } from '#lib/derive/moments.ts';
import { spans, at as valueAt } from '#lib/derive/grid.ts';
import { ALL, volumeUrl } from '#lib/logs/filter.ts';
import { LENGTHS, time, type Length } from '#lib/time/time.svelte.ts';
import { parseAlerts, parseLogVolume, parseTrends } from '#lib/wire/parse.ts';
import type {
	Alert,
	LogVolume,
	Machine,
	MachineTrend,
	Ms,
	ServiceTrend,
	Trends,
	Vitals
} from '#lib/wire/model.ts';
import { Ask } from './ask.svelte.ts';
import { fleet } from './fleet.svelte.ts';
import { alertsUrl, servicePath, trendsUrl, type Span } from './http.ts';
import { recall, remember } from './remember.ts';

/** how long the window must hold still before it is asked for */
const SETTLED = 220;
/** the points of a window, which its spans are rounded to */
const POINTS = 240;

export class History {
	/** the span asked for: the window, once it holds still */
	span = $state.raw<Span>('24h');
	/** the moment in the past, once it holds still: what is asked of the server about it */
	at = $state<Ms | null>(null);
	#remembered = $state.raw<Trends | null>(recall('trends'));
	#trends: Ask<Trends> | null = $state.raw(null);
	#alerts: Ask<Alert[]> | null = $state.raw(null);
	#volume: Ask<LogVolume> | null = $state.raw(null);

	trends: Trends | null = $derived(this.#trends?.value ?? this.#remembered);
	volume: LogVolume | null = $derived(this.#volume?.value ?? null);
	/** what fired in the window or still does; the stream knows the last day's first */
	alerts: readonly Alert[] = $derived.by(() => {
		const asked = this.#alerts?.value;
		if (!asked) return fleet.alerts;
		const known = new Set(fleet.alerts.map((a) => a.id));
		return [...fleet.alerts, ...asked.filter((a) => !known.has(a.id))];
	});
	moments: Moment[] = $derived(
		moments({
			trends: this.trends,
			alerts: this.alerts,
			volume: this.volume,
			machines: fleet.machines,
			services: fleet.services
		})
	);

	#machines = $derived(new Map(this.trends?.machines.map((t) => [t.name as string, t])));
	#services = $derived(new Map(this.trends?.services.map((t) => [servicePath(t), t])));
	machine = (name: string): MachineTrend | null => this.#machines.get(name) ?? null;
	service = (s: { machine: string; name: string }): ServiceTrend | null =>
		this.#services.get(servicePath(s)) ?? null;

	/** when a machine that should be up did not answer */
	away(m: Machine): [Ms, Ms][] {
		const up = m.always_on && this.trends && this.machine(m.name)?.up;
		// one never measured in this window says nothing about when it was away
		if (!up || up.every((v) => v === null)) return [];
		return spans(this.trends!, up, (v) => v === null || v < 0.5);
	}

	/** a machine's measures at `at`, as the grid has them */
	vitals(name: string, at: Ms): (Vitals & { up: number | null }) | null {
		const t = this.trends;
		const m = this.machine(name);
		if (!t || !m) return null;
		const v = (values: readonly (number | null)[]) => valueAt(t, values, at);
		return {
			up: v(m.up),
			cpu: v(m.cpu),
			mem: v(m.mem),
			disk: v(m.disk),
			swap: v(m.swap),
			load1: v(m.load),
			temp: v(m.temp),
			rx: v(m.rx),
			tx: v(m.tx),
			read: v(m.read),
			write: v(m.write)
		};
	}

	/** follows the window; call it where effects may run */
	follow() {
		$effect(() => {
			const { from, to, live } = time.window;
			const length = time.length;
			const next: Span =
				live && length
					? length
					: (() => {
							const by = Math.max(1000, (to - from) / POINTS);
							return { from: Math.floor(from / by) * by, to: Math.ceil(to / by) * by };
						})();
			const now = this.span;
			if (typeof next === 'string') {
				this.span = next;
				return;
			}
			if (typeof now === 'object' && now.from === next.from && now.to === next.to) return;
			const wait = setTimeout(() => (this.span = next), SETTLED);
			return () => clearTimeout(wait);
		});
		$effect(() => {
			const { past, held } = time;
			if (past === null) this.at = null;
			if (past === null || held) return;
			const wait = setTimeout(() => (this.at = past), SETTLED);
			return () => clearTimeout(wait);
		});
		const like = () => true;
		const ms = (s: Span) => (typeof s === 'string' ? LENGTHS[s] : s.to - s.from);
		const every = () => Math.max(30_000, ms(this.span) / POINTS);
		this.#trends = new Ask(() => trendsUrl(this.span), parseTrends, { every, like });
		this.#volume = new Ask(() => volumeUrl(ALL, this.span), parseLogVolume, { every, like });
		// the stream carries the last day's alerts, so only a longer look back needs asking for
		const back = $derived.by((): Length | null => {
			const s = this.span;
			const from = typeof s === 'string' ? LENGTHS[s] : Date.now() - s.from;
			if (from <= LENGTHS['24h'] * 1.01) return null;
			return from <= LENGTHS['7d'] * 1.01 ? '7d' : '30d';
		});
		this.#alerts = new Ask(() => back && alertsUrl(back), parseAlerts, {
			every: () => 60_000,
			like
		});
		$effect(() => {
			if (this.span === '24h' && this.#trends?.value && !this.#trends.behind)
				remember('trends', this.#trends.value);
		});
	}
}

export const history = new History();
