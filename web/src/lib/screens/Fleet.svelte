<!-- The fleet at the moment on screen: how it is in one line, every machine, every service. -->
<script lang="ts">
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { count, dur, hm, sameDay, when } from '#lib/derive/format.ts';
	import { LANES, type LaneName } from '#lib/derive/measures.ts';
	import type { Moment } from '#lib/derive/moments.ts';
	import { endOf, problems, type Health } from '#lib/derive/status.ts';
	import { fleetStood, machineStood } from '#lib/derive/stood.ts';
	import { watch } from '#lib/derive/watch.ts';
	import DialCell from '#lib/fleet/DialCell.svelte';
	import Rests from '#lib/fleet/Rests.svelte';
	import Services from '#lib/fleet/Services.svelte';
	import Table from '#lib/fleet/Table.svelte';
	import Tracks from '#lib/fleet/Tracks.svelte';
	import Happened from '#lib/time/Happened.svelte';
	import Range from '#lib/time/Range.svelte';
	import { visit } from '#lib/time/steps.svelte.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import Choice from '#lib/ui/Choice.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import { pref } from '#lib/ui/prefs.svelte.ts';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import type { Machine } from '#lib/wire/model.ts';

	const VIEWS = [
		['dials', 'Dials'],
		['tracks', 'Tracks'],
		['table', 'Table']
	] as const;
	const LANE_NAMES = ['cpu', 'mem', 'disk', 'load', 'net'] as const satisfies LaneName[];
	const view = pref('view', ['dials', 'tracks', 'table'], 'dials');
	const lane = pref('lane', LANE_NAMES, 'cpu');

	/** the moment the page is laid out for: it follows once the reader lets go, so nothing moves under a drag */
	const settled = $derived(history.at);
	const rests = (m: Machine) =>
		(settled === null ? m.state : machineStood(m, history.trends, history.machine(m.name), settled))
			.kind === 'resting';
	const there = $derived(fleet.machines.filter((m) => !rests(m)));
	const resting = $derived(fleet.machines.filter(rests));
	const wrong = $derived(problems(fleet));

	let had = new Set<string>();
	const watched = $derived.by(() => {
		const list = watch(
			{
				machines: fleet.machines,
				services: fleet.services,
				alerts: fleet.alerts,
				vitals: fleet.vitals,
				trends: history.trends,
				trend: history.service,
				now: clock.minute
			},
			had
		);
		had = new Set(list.map((w) => w.key));
		return list;
	});

	const verdict = $derived.by((): { health: Health; title: string; say: string } => {
		const all = `${count(there.length, 'machine')} and ${count(fleet.services.length, 'service')}`;
		const at = time.past;
		if (at !== null) {
			const { health, title, where } = fleetStood(
				fleet.machines.map((m) => ({ name: m.name, kind: seen.machine(m).kind })),
				fleet.services.map((s) => ({ ...s, health: seen.service(s).health })),
				history.alerts.filter((a) => a.starts_at <= at && endOf(a, clock.now) > at)
			);
			return { health, title, say: where ? `on ${where}` : all };
		}
		const [first] = wrong;
		if (!first) return { health: 'ok', title: 'Everything is up', say: all };
		if (wrong.length > 1)
			return {
				health: first.health,
				title: `${wrong.length} things are wrong`,
				say: `across ${all}`
			};
		const since = first.since === null ? '' : `for ${dur(clock.minute - first.since)}`;
		return {
			health: first.health,
			title: first.title,
			say: [first.where && `on ${first.where}`, since].filter(Boolean).join(', ') || all
		};
	});

	/** what is worth a look now; in the past, what happened nearest to the moment */
	const near = $derived.by((): Moment[] => {
		const at = time.past;
		if (at === null) return [];
		const far = (m: Moment) => {
			const to = m.to ?? clock.minute;
			return m.from <= at && to >= at ? 0 : Math.min(Math.abs(m.from - at), Math.abs(to - at));
		};
		return [...history.moments]
			.sort((a, b) => far(a) - far(b))
			.slice(0, 3)
			.sort((a, b) => a.from - b.from);
	});
	const at = (m: Moment) =>
		sameDay(m.from, time.past ?? clock.minute) ? hm(m.from) : when(m.from, clock.minute);
</script>

<div class="page" class:then={time.past !== null}>
	<div class="top">
		<header>
			<Glyph is={verdict.health} size={18} />
			<h1>{verdict.title}</h1>
			<p>{verdict.say}</p>
		</header>
		<div class="fold" class:shut={viewport.phone && settled !== null}>
			<div class="look">
				{#if time.past !== null && !viewport.phone}
					{#each near as m (m.key)}
						<button type="button" onclick={() => visit(m)}>
							<Glyph is={m.health} size={10} /><span class="ell">{m.title} at {at(m)}</span>
						</button>
					{/each}
				{:else}
					{#each watched.slice(0, 3) as w (w.key)}
						<a href={w.href}><Glyph is={w.health} size={10} /><span class="ell">{w.say}</span></a>
					{/each}
				{/if}
			</div>
		</div>
	</div>

	{#if wrong.length > 1}
		<div class="fold" class:shut={settled !== null} inert={time.past !== null}>
			<ul class="wrong">
				{#each wrong as p (p.key)}
					<li>
						<a href={p.href}>
							<Glyph is={p.health} />
							<b class="ell">{p.title}</b>
							{#if p.where}<span>{p.where}</span>{/if}
							{#if p.since !== null}<time>{dur(clock.minute - p.since)}</time>{/if}
						</a>
					</li>
				{/each}
			</ul>
		</div>
	{/if}

	<div class="bar">
		<h2>Machines</h2>
		<Choice
			label="Show machines as"
			options={VIEWS}
			value={view.value}
			choose={(v) => (view.value = v)}
		/>
		{#if view.value === 'tracks'}
			<div class="lanes">
				<Choice
					label="Measure"
					options={LANE_NAMES.map((n) => [n, LANES[n]] as const)}
					value={lane.value}
					choose={(v) => (lane.value = v)}
					wide={viewport.phone}
				/>
			</div>
		{/if}
	</div>
	{#if view.value === 'tracks'}
		<Tracks machines={there} lane={lane.value} />
	{:else}
		<div class="panel">
			{#if view.value === 'dials'}
				<div class="cells">
					{#each there as machine (machine.name)}<DialCell {machine} />{/each}
				</div>
				<Rests machines={resting} />
			{:else}
				<Table machines={[...there, ...resting]} />
			{/if}
		</div>
	{/if}

	<div class="columns">
		<section>
			<div class="bar">
				<h2>Services</h2>
				{#if viewport.phone}<Range />{/if}
			</div>
			<Services services={fleet.services} />
		</section>
		<aside>
			<div class="bar"><h2>What happened</h2></div>
			<Happened most={viewport.phone ? 5 : 14} />
		</aside>
	</div>
</div>

<style>
	.top {
		display: grid;
		grid-template-columns: minmax(0, 1fr) var(--aside);
		column-gap: var(--gap);
		align-items: center;
		padding: 24px 0 20px;
	}
	header {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		column-gap: 12px;
		align-items: center;
	}
	p {
		grid-column: 2;
		color: var(--mute);
	}
	.look {
		display: grid;
		align-content: center;
		gap: 2px;
		min-height: 64px;
	}
	.look > * {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		color: var(--ink2);
		font-size: 13px;
		line-height: 20px;
	}
	/* what is said of now alone: it keeps its room while the moment is dragged, then folds away */
	.fold {
		display: grid;
		grid-template-rows: 1fr;
		transition: grid-template-rows 0.2s;
	}
	.shut {
		grid-template-rows: 0fr;
	}
	.then .wrong {
		visibility: hidden;
	}
	.wrong {
		min-height: 0;
		overflow: hidden;
	}
	.wrong::after {
		content: '';
		display: block;
		height: 20px;
		border-top: 1px solid var(--rule);
	}
	.wrong a {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 40px;
		border-top: 1px solid var(--rule);
	}
	.wrong b {
		font-weight: 500;
	}
	.wrong span,
	.wrong time {
		color: var(--mute);
		font-size: 13px;
		white-space: nowrap;
	}
	.wrong time {
		margin-left: auto;
	}
	.bar > :global(:nth-child(2)) {
		margin-left: 0;
	}
	.lanes {
		padding-left: 16px;
		border-left: 1px solid var(--rule);
	}
	.panel {
		margin-top: 4px;
		border: 1px solid var(--rule);
		border-radius: 12px;
		background: var(--panel);
		overflow: hidden;
	}
	.cells,
	.panel > :global(.rests) {
		margin: -1px 0 0 -1px;
	}
	.cells {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(270px, 1fr));
	}
	.columns {
		margin-top: 24px;
	}
	@media (hover: hover) and (pointer: fine) {
		.look > :hover,
		.wrong a:hover b {
			text-decoration: underline;
			text-decoration-color: var(--mute);
			text-underline-offset: 3px;
		}
	}
	@media (max-width: 760px) {
		.top {
			display: block;
			padding: 4px 0 8px;
		}
		.then h1 {
			overflow: hidden;
			text-overflow: ellipsis;
			white-space: nowrap;
		}
		.then .look {
			visibility: hidden;
		}
		.look {
			min-height: 0;
			gap: 0;
			overflow: hidden;
		}
		.look > * {
			width: 100%;
			height: 40px;
			padding-left: 4px;
			gap: 12px;
			font-size: 15px;
		}
		.bar {
			flex-wrap: wrap;
			justify-content: space-between;
			padding: 4px 0 8px;
		}
		.lanes {
			width: 100%;
			padding: 0;
			border: 0;
		}
		.panel {
			margin: 0 calc(-1 * var(--pad));
			border-width: 1px 0;
			border-radius: 0;
			background: none;
		}
		.cells {
			display: block;
		}
		.wrong a {
			height: 48px;
		}
		.columns {
			margin-top: 16px;
			display: flex;
			flex-direction: column;
			align-items: stretch;
			gap: 16px;
		}
		aside {
			order: -1;
		}
	}
</style>
