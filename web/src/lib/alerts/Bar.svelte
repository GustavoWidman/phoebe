<!-- When it was wrong, on the shared axis: all of it, and over it the alerts that led. -->
<script lang="ts">
	import Axis from '#lib/time/Axis.svelte';
	import { time } from '#lib/time/time.svelte.ts';
	import type { Ms } from '#lib/wire/model.ts';

	type Span = readonly [Ms, Ms];
	let {
		lead,
		all = [],
		health
	}: { lead: readonly Span[]; all?: readonly Span[]; health: 'bad' | 'warn' } = $props();

	const place = (at: Ms) => {
		const { from, to } = time.shown;
		return Math.max(-0.01, Math.min(1.01, (at - from) / (to - from))) * 100;
	};
</script>

<Axis>
	{#each [...lead, ...all] as [from, to], i (i)}
		{@const a = place(from)}
		{@const b = place(to)}
		{#if b > 0 && a < 100}
			<i data-health={health} class:rest={i >= lead.length} style:left="{a}%" style:width="{b - a}%"
			></i>
		{/if}
	{/each}
</Axis>

<style>
	i {
		position: absolute;
		top: calc(50% - 6px);
		height: 12px;
		min-width: 3px;
		border-radius: 2px;
		background: var(--warn);
	}
	[data-health='bad'] {
		background: var(--bad);
	}
	.rest {
		opacity: 0.3;
	}
</style>
