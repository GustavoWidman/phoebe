<!-- A machine at a glance: its dials, what they leave out, and whether it is there at all. -->
<script lang="ts">
	import { clock } from '#lib/data/clock.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { say, when } from '#lib/derive/format.ts';
	import { healthOf, measure, type MeasureName } from '#lib/derive/measures.ts';
	import Reading from '#lib/dials/Reading.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import type { Machine } from '#lib/wire/model.ts';

	let { machine }: { machine: Machine } = $props();

	const DIALS: MeasureName[] = ['cpu', 'mem', 'disk'];
	const it = $derived(seen.machine(machine));
	const vitals = $derived(seen.vitals(machine.name));
	const cores = $derived(machine.hardware?.cores ?? null);
	/** few machines measure their heat; the rest say how much they swapped */
	const heat = $derived(!!history.machine(machine.name)?.temp.some((v) => v !== null));
	const facts = $derived<MeasureName[]>(['load', 'rx', heat ? 'temp' : 'swap', 'tx']);
	const here = $derived(it.kind === 'up' || it.kind === 'unknown');
</script>

<article data-machine={machine.name} data-kind={it.kind}>
	<header>
		<Glyph is={it.health} />
		<a class="ell" href="/machines/{encodeURIComponent(machine.name)}">{machine.name}</a>
		<span class="ell">{here ? it.say : ''}</span>
	</header>
	<div class="dials" class:gone={!here}>
		{#each DIALS as name (name)}<Reading {machine} {name} />{/each}
	</div>
	<dl class:gone={!here}>
		{#each facts as name (name)}
			{@const value = vitals && measure(name).read(vitals)}
			{@const health = healthOf(name, value, machine)}
			<div>
				<dt>{measure(name).label}</dt>
				<dd class="m" class:is-warn={health === 'warn'} class:is-bad={health === 'bad'}>
					{say(measure(name).write(value))}{#if name === 'load' && cores && value !== null}<span
							class="of"
						>
							{' '}of {cores}
						</span>{/if}
				</dd>
			</div>
		{/each}
	</dl>
	{#if !here}
		<p class="away" class:is-bad={it.kind === 'down'}>
			{it.say}{#if it.since !== null}, since {when(it.since, clock.minute)}{/if}
		</p>
	{/if}
</article>

<style>
	article {
		position: relative;
		container-type: inline-size;
		padding: 16px;
		border: 1px solid var(--rule);
		border-width: 1px 0 0 1px;
	}
	header {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 12px;
	}
	header a {
		font-size: 15px;
		font-weight: 600;
	}
	/* the whole cell leads to the machine */
	header a::after {
		content: '';
		position: absolute;
		inset: 0;
	}
	header span {
		margin-left: auto;
		color: var(--mute);
		font-size: 13px;
	}
	.dials {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		--d: min(104px, (100cqw - 16px) / 3);
	}
	dl {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 4px 20px;
		margin-top: 12px;
	}
	dl div {
		display: flex;
		justify-content: space-between;
		gap: 8px;
		min-width: 0;
		font-size: 13px;
	}
	dt {
		color: var(--mute);
	}
	dd {
		color: var(--ink2);
		font-size: 12px;
		line-height: 19px;
		white-space: nowrap;
	}
	.is-warn {
		color: var(--warn-ink);
	}
	.is-bad {
		color: var(--bad);
	}
	.gone {
		visibility: hidden;
	}
	.away {
		position: absolute;
		inset: 48px 16px 16px;
		display: grid;
		place-items: center;
		color: var(--mute);
		text-align: center;
		text-wrap: balance;
		pointer-events: none;
	}
	.away.is-bad {
		color: var(--bad);
	}
	@media (hover: hover) and (pointer: fine) {
		article:hover header a {
			text-decoration: underline;
			text-decoration-color: var(--mute);
			text-underline-offset: 3px;
		}
	}
	@media (max-width: 760px) {
		article {
			display: grid;
			grid-template-columns: minmax(0, 1fr) auto;
			grid-template-rows: auto auto;
			align-content: center;
			column-gap: 8px;
			height: 98px;
			padding: 8px 16px;
			border-left: 0;
		}
		header {
			display: grid;
			grid-template-columns: auto minmax(0, 1fr);
			gap: 2px 8px;
			align-self: end;
			margin: 0;
		}
		header a {
			font-size: 16px;
		}
		header span {
			grid-column: 1 / 3;
			margin: 0;
		}
		.dials {
			grid-area: 1 / 2 / 3 / 3;
			gap: 6px;
			--d: min(78px, 21vw);
		}
		dl {
			display: block;
			align-self: start;
			margin: 2px 0 0;
		}
		dl div {
			justify-content: flex-start;
			gap: 6px;
		}
		dl div:nth-child(n + 2) {
			display: none;
		}
		dd {
			font-size: 13px;
		}
		.of {
			display: none;
		}
		.away {
			position: static;
			grid-area: 2 / 1 / 3 / 3;
			justify-items: start;
			font-size: 15px;
		}
		.dials.gone,
		dl.gone {
			display: none;
		}
		article:active {
			background: var(--press);
		}
	}
</style>
