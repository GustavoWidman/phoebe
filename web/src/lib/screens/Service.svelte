<!-- One service at the moment on screen: its checks, how fast each node reaches it, its log. -->
<script lang="ts">
	import Checks from '#lib/charts/Checks.svelte';
	import Lane from '#lib/charts/Lane.svelte';
	import MachineLane from '#lib/charts/MachineLane.svelte';
	import Track from '#lib/charts/Track.svelte';
	import { Ask } from '#lib/data/ask.svelte.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { latencyUrl } from '#lib/data/http.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { DAY, count, day, dur, latency, say, when } from '#lib/derive/format.ts';
	import { at as valueAt, indexAt } from '#lib/derive/grid.ts';
	import { measure } from '#lib/derive/measures.ts';
	import { evidence, hostOf, targetName, type Health } from '#lib/derive/status.ts';
	import Peek from '#lib/logs/Peek.svelte';
	import AsOfNow from '#lib/time/AsOfNow.svelte';
	import Axis from '#lib/time/Axis.svelte';
	import Happened from '#lib/time/Happened.svelte';
	import Range from '#lib/time/Range.svelte';
	import { time } from '#lib/time/time.svelte.ts';
	import Facts from '#lib/ui/Facts.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Title from '#lib/ui/Title.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import { parseLatency } from '#lib/wire/parse.ts';
	import type { Ms, Service } from '#lib/wire/model.ts';

	let { service }: { service: Service } = $props();

	const it = $derived(seen.service(service));
	const trend = $derived(history.service(service));
	const host = $derived(fleet.machineBy.get(service.machine));
	const asked = new Ask(
		() => (service.probes.length ? latencyUrl(service, history.span) : null),
		parseLatency,
		{ every: () => 30_000, like: () => true }
	);
	const lines = $derived(asked.value?.nodes ?? []);
	/** the nodes that check it, in the fleet's order, whether or not their readings are here yet */
	const nodes = $derived.by(() => {
		const from = new Set(service.probes.flatMap((p) => p.views.map((v) => v.node)));
		return fleet.nodes.map((n) => n.name).filter((n) => from.has(n));
	});
	const failing = (at: Ms, node: string) =>
		lines.find((l) => l.node === node)?.failing.some(([a, b]) => a <= at && at <= b) ?? false;
	const node = (name: string): { health: Health; say: string } => {
		const values = lines.find((l) => l.node === name)?.values;
		const past = time.past;
		if (past === null) {
			const views = service.probes.flatMap((p) => p.views.filter((v) => v.node === name));
			if (views.some((v) => !v.ok)) return { health: 'bad', say: 'no answer' };
			const last = values?.at(-1) ?? values?.at(-2) ?? null;
			return { health: 'ok', say: say(latency(last)) };
		}
		if (failing(past, name)) return { health: 'bad', say: 'no answer' };
		const value = values && asked.value ? valueAt(asked.value, values, past) : null;
		return { health: value === null ? 'unknown' : 'ok', say: say(latency(value)) };
	};
	/** one scale for every node, so that one can be told slower than another */
	const top = $derived.by(() => {
		const known = lines.flatMap((l) => l.values.filter((v) => v !== null)).sort((a, b) => a - b);
		return (known[Math.ceil(known.length * 0.975) - 1] ?? 0) * 1.15;
	});

	const percent = (share: number) => `${+(Math.floor(share * 1000) / 10).toFixed(1)}%`;
	const passed = $derived.by(() => {
		const grid = history.trends;
		if (!trend || !grid) return null;
		const { from, to } = time.window;
		const part = trend.up
			.slice(Math.max(0, indexAt(grid, from)), indexAt(grid, to) + 1)
			.filter((v) => v !== null);
		return part.length ? part.reduce((sum, v) => sum + v, 0) / part.length : null;
	});
	const read = (at: Ms) => {
		const share = trend && history.trends ? valueAt(history.trends, trend.up, at) : null;
		return share === null ? 'Not measured' : `${percent(share)} ${watched.good}`;
	};
	const watched = $derived(evidence(service));

	const certs = $derived([
		...new Map(
			service.probes.flatMap((p) =>
				p.cert_expires_at === null ? [] : [[hostOf(p.target), p.cert_expires_at] as const]
			)
		)
	]);
	const unit = $derived(service.unit);
	const beat = $derived(service.heartbeat);
	const machineHref = $derived(`/machines/${encodeURIComponent(service.machine)}`);
	const KINDS = { http: 'HTTP', tcp: 'TCP', smtp: 'SMTP', imap: 'IMAP', dns: 'DNS' };
</script>

<div class="page" data-service="{service.machine}/{service.name}">
	<Title health={it.health} title={service.name}>
		{it.say}{#if time.past === null && it.since !== null && it.health !== 'ok'}{' '}for {dur(
				clock.minute - it.since
			)}{:else if it.health === 'ok' && nodes.length && time.past === null}, reached by {nodes.length ===
			1
				? nodes[0]
				: `all ${nodes.length} nodes`}{/if}
	</Title>
	{#if viewport.phone}<div class="bar">
			<h2>History</h2>
			<Range />
		</div>{/if}

	<div class="columns">
		<div>
			<Track short>
				{#snippet name()}
					{watched.of}<b class="m">{passed === null ? '–' : percent(passed)}</b>
				{/snippet}
				<Axis {read}>
					<div class="checks"><Checks grid={history.trends} values={trend?.up ?? null} /></div>
				</Axis>
			</Track>
			{#each nodes as from (from)}
				{@const how = node(from)}
				{@const line = lines.find((l) => l.node === from)}
				<Track>
					{#snippet name()}
						<Glyph is={how.health} size={10} />from {from}
						<b class="m" class:is-bad={how.health === 'bad'}>{how.say}</b>
					{/snippet}
					<Lane
						label="Latency from {from}"
						metric="latency"
						grid={asked.value}
						lines={line ? [line] : []}
						least={top}
						read={(at) =>
							failing(at, from)
								? 'no answer'
								: say(latency(line && asked.value ? valueAt(asked.value, line.values, at) : null))}
					/>
				</Track>
			{/each}
			{#if host}
				{#each ['cpu', 'mem'] as const as lane (lane)}
					{@const vitals = seen.vitals(host.name)}
					<Track>
						{#snippet name()}
							{host.name}
							{lane === 'cpu' ? 'CPU' : 'memory'}
							<b class="m">{say(measure(lane).write(vitals && measure(lane).read(vitals)))}</b>
						{/snippet}
						<MachineLane machine={host} name={lane} />
					</Track>
				{/each}
			{/if}
			{#if unit}<Peek of={{ machine: [service.machine], unit: [unit.name] }} />{/if}
		</div>
		<aside>
			{#if service.probes.length}
				<section>
					<h2>Checked at</h2>
					{#each service.probes as p (p.kind + p.target)}
						<p class="target">
							<b>{KINDS[p.kind]}</b><span class="m">{targetName(p.target)}</span>
						</p>
					{/each}
				</section>
			{/if}
			<section>
				<h2>Runs as<AsOfNow /></h2>
				<Facts
					of={[
						['Machine', service.machine, machineHref],
						unit && ['Unit', unit.name],
						unit && ['State', unit.state],
						unit?.timer != null && ['Timer', unit.timer.active ? 'active' : 'stopped'],
						unit?.timer?.ran_at != null && ['Last run', when(unit.timer.ran_at, clock.minute)],
						unit?.since != null &&
							!(unit.timer && unit.state === 'inactive') && [
								'Since',
								when(unit.since, clock.minute)
							],
						beat && ['Heartbeat', `${beat.state}, due every ${dur(beat.within_ms)}`],
						beat?.healthy_at != null && ['Last heard', when(beat.healthy_at, clock.minute)]
					]}
				/>
			</section>
			{#if certs.length}
				<section>
					<h2>{certs.length > 1 ? 'Certificates' : 'Certificate'}</h2>
					{#each certs as [name, until] (name)}
						{@const left = Math.max(0, Math.floor((until - clock.minute) / DAY))}
						<div class="cert">
							<span class="ell">{name}</span>
							<b class:is-warn={left < 21}>{count(left, 'day')}</b>
							<small>until {day(until)}</small>
						</div>
					{/each}
				</section>
			{/if}
			<section>
				<h2>What happened</h2>
				<Happened
					of={(m) => m.machine === service.machine && m.services.includes(service.name)}
					most={8}
				/>
			</section>
		</aside>
	</div>
</div>

<style>
	b {
		margin-left: auto;
		font-weight: 400;
	}
	.checks {
		position: absolute;
		inset: 10px 0;
	}
	.target {
		display: flex;
		gap: 10px;
		padding: 2px 0;
	}
	.target b {
		width: 36px;
		margin: 0;
		color: var(--mute);
		font-size: 12px;
		line-height: 20px;
		flex: none;
	}
	.target span {
		font-size: 12px;
		line-height: 20px;
		overflow-wrap: anywhere;
	}
	.cert {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		padding: 2px 0 6px;
		font-size: 13px;
	}
	small {
		color: var(--mute);
		font-size: 12px;
	}
	@media (max-width: 760px) {
		.cert {
			font-size: 15px;
		}
		.target span,
		small {
			font-size: 13px;
		}
	}
</style>
