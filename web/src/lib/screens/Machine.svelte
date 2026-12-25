<!-- One machine at the moment on screen: everything measured on it, its log, and what it holds. -->
<script lang="ts">
	import MachineLane from '#lib/charts/MachineLane.svelte';
	import Track from '#lib/charts/Track.svelte';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { count, latency, pct, say, size, when } from '#lib/derive/format.ts';
	import {
		LANES,
		cores,
		measure,
		measuresOf,
		type LaneName,
		type MeasureName
	} from '#lib/derive/measures.ts';
	import Reading from '#lib/dials/Reading.svelte';
	import Peek from '#lib/logs/Peek.svelte';
	import AsOfNow from '#lib/time/AsOfNow.svelte';
	import Happened from '#lib/time/Happened.svelte';
	import Range from '#lib/time/Range.svelte';
	import Facts from '#lib/ui/Facts.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Title from '#lib/ui/Title.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import type { Machine } from '#lib/wire/model.ts';

	let { machine }: { machine: Machine } = $props();

	const it = $derived(seen.machine(machine));
	const vitals = $derived(seen.vitals(machine.name));
	const trend = $derived(history.machine(machine.name));
	const services = $derived(fleet.services.filter((s) => s.machine === machine.name));
	const up = $derived(machine.state.kind === 'up' ? machine.state : null);

	/** what this machine measures: few have a sensor for their heat, some have no swap */
	const measured = (name: MeasureName) =>
		!!trend?.[name].some((v) => v !== null) ||
		measure(name).read(fleet.vitals(machine.name) ?? ({} as never)) != null;
	const lanes = $derived(
		(Object.keys(LANES) as LaneName[]).filter((l) => measuresOf(l).some(measured))
	);
	const dials = $derived(
		lanes.filter((l): l is LaneName & MeasureName => l !== 'net' && l !== 'io')
	);
	const reading = (name: MeasureName) =>
		say(measure(name).write(vitals && measure(name).read(vitals)));
	const e = encodeURIComponent;
</script>

<div class="page" data-machine={machine.name}>
	<Title health={it.health} title={machine.name}>
		{it.say}{#if it.kind !== 'up' && it.since !== null}, since {when(it.since, clock.minute)}{/if}
	</Title>

	{#if viewport.phone && lanes.length}
		<div class="dials">
			{#each dials as name (name)}<Reading {machine} {name} size="lg" />{/each}
		</div>
		<div class="bar">
			<h2>History</h2>
			<Range />
		</div>
	{/if}

	<div class="columns">
		<div>
			{#each lanes as lane (lane)}
				{@const [first, second] = measuresOf(lane)}
				<Track>
					{#snippet name()}
						{#if second}
							{LANES[lane]}
							<span class="pair">
								{#each [first, second] as n, i (n)}
									<i class:dashed={i}></i><span>{measure(n).label}</span><b class="m">
										{reading(n)}
									</b>
								{/each}
							</span>
						{:else}
							{#if !viewport.phone}<Reading {machine} name={first} size="sm" />{/if}
							<span>
								{LANES[lane]}{#if lane === 'load' && machine.hardware}<small>
										{' '}of {count(cores(machine), 'core')}
									</small>{/if}
							</span>
							{#if viewport.phone}<b class="m">{reading(first)}</b>{/if}
						{/if}
					{/snippet}
					<MachineLane {machine} name={lane} />
				</Track>
			{/each}
			<!-- what it measures says how far down the log starts -->
			{#if lanes.length || history.measured}
				{#if !lanes.length}
					<p class="never">It has not answered in this window, so there is nothing to draw.</p>
				{/if}
				<Peek of={{ machine: [machine.name] }} />
			{/if}
		</div>
		<aside>
			{#if up?.volumes.length}
				<section>
					<h2>Volumes<AsOfNow /></h2>
					{#each up.volumes as v (v.mount)}
						{@const health = v.used >= 0.9 ? 'bad' : v.used >= 0.85 ? 'warn' : 'ok'}
						<div class="volume" data-health={health}>
							<span class="ell">{v.mount}</span><b class="m">{say(pct(v.used))}</b>
							<i><i style:width="{v.used * 100}%"></i></i>
							<small>{say(size(v.bytes * (1 - v.used)))} free of {say(size(v.bytes))}</small>
						</div>
					{/each}
				</section>
			{/if}
			{#if up?.units}
				<section>
					<h2>Units<AsOfNow /></h2>
					{#each up.units.failed as unit (unit.name)}
						<p class="unit">
							<Glyph is="bad" size={10} /><span class="ell">{unit.name}</span>
							{#if unit.since !== null}<time>{when(unit.since, clock.minute)}</time>{/if}
						</p>
					{/each}
					<p class="mute">
						{up.units.active} active, {up.units.failed.length || 'none'} failed
					</p>
				</section>
			{/if}
			{#if services.length}
				<section>
					<h2>Services</h2>
					{#each services as s (s.name)}
						{@const how = seen.service(s)}
						<a class="service" href="/machines/{e(s.machine)}/services/{e(s.name)}">
							<Glyph is={how.health} size={10} /><span class="ell">{s.name}</span>
							<span class="m">{how.latency === null ? '' : say(latency(how.latency))}</span>
						</a>
					{/each}
				</section>
			{/if}
			{#if machine.hardware}
				<section>
					<h2>Hardware</h2>
					<Facts
						of={[
							['Processor', `${count(cores(machine), 'core')}, ${machine.hardware.arch}`],
							['Memory', say(size(machine.hardware.mem_bytes))],
							['System', machine.os === 'darwin' ? 'macOS' : 'NixOS']
						]}
					/>
				</section>
			{/if}
			<section>
				<h2>What happened</h2>
				<Happened of={(m) => m.machine === machine.name} most={8} />
			</section>
		</aside>
	</div>
</div>

<style>
	.dials {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		justify-items: center;
		gap: 16px 0;
		padding: 0 0 12px;
		--d: 100px;
	}
	small {
		color: var(--mute);
		font-size: inherit;
	}
	.pair {
		display: grid;
		grid-template-columns: 14px 32px 76px;
		align-items: center;
		column-gap: 6px;
		margin-left: auto;
		color: var(--mute);
		font-size: 12px;
		line-height: 18px;
	}
	.pair i {
		border-top: 1.5px solid var(--ink2);
	}
	.pair .dashed {
		border-top: 1.5px dashed var(--mute);
	}
	b {
		color: var(--ink);
		font-weight: 400;
		text-align: right;
	}
	.never {
		padding: 32px 0;
		border: 1px solid var(--rule);
		border-width: 1px 0;
		color: var(--mute);
	}
	.volume {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		row-gap: 4px;
		padding-bottom: 10px;
		font-size: 13px;
	}
	.volume > i {
		grid-column: 1 / 3;
		height: 4px;
		border-radius: 2px;
		background: var(--rule2);
		overflow: hidden;
	}
	.volume i i {
		display: block;
		height: 100%;
		background: var(--ink);
	}
	[data-health='warn'] i i {
		background: var(--warn);
	}
	[data-health='bad'] i i {
		background: var(--bad);
	}
	.volume small {
		grid-column: 1 / 3;
		font-size: 12px;
	}
	.unit,
	.service {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 28px;
		font-size: 13px;
	}
	.unit time,
	.service .m {
		margin-left: auto;
		color: var(--mute);
		font-size: 12px;
		white-space: nowrap;
	}
	.service {
		margin: 0 -8px;
		padding: 0 8px;
		border-radius: 8px;
	}
	@media (hover: hover) and (pointer: fine) {
		.service:hover {
			background: var(--press);
		}
	}
	@media (max-width: 760px) {
		b {
			margin-left: auto;
		}
		.pair {
			grid-template-columns: auto auto auto auto auto auto;
			font-size: 13px;
		}
		.pair i {
			width: 12px;
		}
		.pair b {
			min-width: 68px;
			margin: 0;
		}
		.volume,
		.unit,
		.service {
			font-size: 15px;
		}
		.volume small,
		.unit time,
		.service .m {
			font-size: 13px;
		}
		.unit,
		.service {
			height: 46px;
		}
	}
</style>
