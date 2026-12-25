<!-- Every service: how it is, how long it takes, and its checks over the window. -->
<script lang="ts">
	import Checks from '#lib/charts/Checks.svelte';
	import { history } from '#lib/data/history.svelte.ts';
	import { servicePath } from '#lib/data/http.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { latency, say } from '#lib/derive/format.ts';
	import Axis from '#lib/time/Axis.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import type { Service } from '#lib/wire/model.ts';

	let { services }: { services: readonly Service[] } = $props();
	const e = encodeURIComponent;
</script>

<div class="services">
	{#each services as s (servicePath(s))}
		{@const it = seen.service(s)}
		<div class="row" data-service={servicePath(s)} data-health={it.health}>
			<a href="/machines/{e(s.machine)}/services/{e(s.name)}">
				<Glyph is={it.health} size={10} />
				<span class="ell name">{s.name}</span>
				<span class="ell on">{s.machine}</span>
				<span class="m latency">{it.latency === null ? '' : say(latency(it.latency))}</span>
			</a>
			<div class="checks">
				<Checks grid={history.trends} values={history.service(s)?.up ?? null} />
			</div>
		</div>
	{/each}
	{#if !viewport.phone}<div class="over"><Axis /></div>{/if}
</div>

<style>
	.services {
		position: relative;
		border-top: 1px solid var(--rule);
	}
	.row {
		display: grid;
		grid-template-columns: var(--gutter) minmax(0, 1fr);
		column-gap: var(--gap);
		align-items: center;
		height: 30px;
	}
	a {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto 58px;
		align-items: center;
		gap: 8px;
		height: 100%;
		margin: 0 -8px;
		padding: 0 8px;
		border-radius: 8px;
		font-size: 13px;
	}
	.on {
		color: var(--mute);
	}
	.latency {
		color: var(--ink2);
		font-size: 12px;
		text-align: right;
		white-space: nowrap;
	}
	.checks {
		position: relative;
		height: 16px;
	}
	/* one axis lies over all of them, so the playhead runs through every service */
	.over {
		position: absolute;
		inset: 0 0 0 calc(var(--gutter) + var(--gap));
	}
	[data-health='bad'] .name {
		color: var(--bad);
	}
	[data-health='warn'] .name {
		color: var(--warn-ink);
	}
	@media (hover: hover) and (pointer: fine) {
		a:hover {
			background: var(--press);
		}
	}
	@media (max-width: 1240px) {
		a {
			grid-template-columns: auto minmax(0, 1fr) 58px;
		}
		.on {
			display: none;
		}
	}
	@media (max-width: 760px) {
		.row {
			position: relative;
			grid-template-columns: minmax(0, 1fr) 96px;
			column-gap: 12px;
			height: 48px;
			border-bottom: 1px solid var(--rule);
		}
		a {
			grid-template-columns: auto auto minmax(0, 1fr) auto;
			margin: 0;
			padding: 0;
			font-size: 15px;
		}
		a::after {
			content: '';
			position: absolute;
			inset: 0;
		}
		.on {
			display: block;
		}
		.on,
		.latency {
			font-size: 13px;
		}
		.checks {
			height: 20px;
		}
		.row:active {
			background: var(--press);
		}
	}
</style>
