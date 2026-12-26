/**
 * The fleet, kept current by `/api/stream`: the whole of it on connect, then what changes. The
 * app opens on what this device saw last ([remember.ts]) and the stream corrects it. Each
 * machine, service and alert stays the same object until something about it changes, so a
 * screen draws again only what did.
 */
import { lookForNewer } from '#lib/newer.ts';
import { SCHEMA, parseStreamEvent } from '#lib/wire/parse.ts';
import type {
	Alert,
	Hostname,
	Machine,
	Ms,
	Node,
	Pulse,
	Service,
	Snapshot,
	StreamEvent,
	Vitals
} from '#lib/wire/model.ts';
import { clock } from './clock.svelte.ts';
import { servicePath } from './http.ts';
import { recall, remember } from './remember.ts';
import { patch, settle, settleList } from './same.ts';
import { stream } from './stream.ts';

const named = (x: { name: string }) => x.name;
const NOTHING: Pulse = { at: 0, machines: {}, latency: {} };

/** a scrape arrives every 15 s, so a silence this long has missed two */
const LATE = 40_000;
/** how long a lost connection stays unsaid: most come back at once */
const PATIENCE = 4_000;

export type Freshness =
	/** following the fleet */
	| 'live'
	/** showing what was known last while it connects */
	| 'opening'
	/** the connection is gone, and has been long enough to say so */
	| 'lost';

export class Fleet {
	servedBy = $state<Hostname | null>(null);
	nodes = $state.raw<Node[]>([]);
	machines = $state.raw<Machine[]>([]);
	services = $state.raw<Service[]>([]);
	/** firing, newest first, then resolved within a day, newest first */
	alerts = $state.raw<Alert[]>([]);
	pulse = $state.raw<Pulse>(NOTHING);

	/** whether there is a fleet to show at all */
	known = $state(false);
	#open = $state(false);
	/** on this device's clock: the last scrape that arrived, and when the wait for one began */
	#heardAt = $state<Ms>(0);
	#waitingSince = $state<Ms>(Date.now());

	machineBy = $derived(new Map(this.machines.map((m) => [m.name as string, m])));
	/** by {@link servicePath} */
	serviceBy = $derived(new Map(this.services.map((s) => [servicePath(s), s])));
	alertBy = $derived(new Map(this.alerts.map((a) => [a.id as string, a])));
	firing = $derived(this.alerts.filter((a) => a.state.kind === 'firing'));

	freshness: Freshness = $derived(
		this.#open && clock.real - this.#heardAt < LATE
			? 'live'
			: clock.real - Math.max(this.#waitingSince, this.#open ? this.#heardAt + LATE : 0) < PATIENCE
				? 'opening'
				: 'lost'
	);

	constructor() {
		const kept = recall('fleet');
		if (kept) this.#take(kept);
		clock.set(Date.now() + (recall('skew') ?? 0));
	}

	vitals = (machine: string): Vitals | null => this.pulse.machines[machine] ?? null;
	latency = (service: { machine: string; name: string }): number | null =>
		this.pulse.latency[servicePath(service)] ?? null;

	#take(s: Snapshot) {
		this.servedBy = s.served_by;
		this.nodes = settleList(this.nodes, s.nodes, named);
		this.machines = settleList(this.machines, s.machines, named);
		this.services = settleList(this.services, s.services, servicePath);
		this.alerts = settleList(this.alerts, s.alerts, (a) => a.id);
		this.pulse = settle(this.pulse, s.pulse);
		this.known = true;
	}

	#hear(at: Ms) {
		this.#heardAt = Date.now();
		clock.set(at);
	}

	#apply(e: StreamEvent) {
		switch (e.kind) {
			case 'fleet':
				if (e.schema !== SCHEMA) return lookForNewer();
				this.#take(e);
				this.#hear(e.pulse.at);
				return;
			case 'change':
				if (e.nodes) this.nodes = settleList(this.nodes, e.nodes, named);
				this.machines = patch(this.machines, e.machines, named);
				this.services = patch(this.services, e.services, servicePath);
				if (e.alerts) this.alerts = settleList(this.alerts, e.alerts, (a) => a.id);
				return;
			case 'pulse':
				this.pulse = e;
				this.#hear(e.at);
		}
	}

	/** opens the stream; returns what closes it */
	connect(): () => void {
		const keep = () => {
			if (!this.known || !this.servedBy) return;
			remember('skew', clock.skew);
			remember('fleet', {
				schema: SCHEMA,
				served_by: this.servedBy,
				nodes: this.nodes,
				machines: this.machines,
				services: this.services,
				alerts: this.alerts,
				pulse: this.pulse
			});
		};
		const shown = () => {
			if (document.hidden) return keep();
			// whatever the connection missed while away gets its chance to arrive
			this.#waitingSince = Date.now();
		};
		const close = stream<StreamEvent>(() => '/api/stream', {
			parse: parseStreamEvent,
			events: (events) => events.forEach((e) => this.#apply(e)),
			open: (open) => {
				if (this.#open && !open) this.#waitingSince = Date.now();
				this.#open = open;
			}
		});
		const every = setInterval(keep, 60_000);
		document.addEventListener('visibilitychange', shown);
		addEventListener('pagehide', keep);
		return () => {
			close();
			clearInterval(every);
			document.removeEventListener('visibilitychange', shown);
			removeEventListener('pagehide', keep);
		};
	}
}

export const fleet = new Fleet();
