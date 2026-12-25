<!-- How many lines the search has over the window, and how many of them are errors. -->
<script lang="ts">
	import { count, number } from '#lib/derive/format.ts';
	import Axis from '#lib/time/Axis.svelte';
	import { time } from '#lib/time/time.svelte.ts';
	import type { Level, LogVolume, Ms } from '#lib/wire/model.ts';
	import { bars } from './bars.ts';
	import { lines } from './names.ts';

	let { volume, level }: { volume: LogVolume | null; level: Level | null } = $props();

	const drawn = $derived(volume && bars(volume, level));
	const frame = $derived.by(() => {
		if (!volume) return '0 0 1 100';
		const { from, to } = time.shown;
		const { from: start, step_ms: by } = volume;
		return `${(((from - start) / by) * 10).toFixed(2)} 0 ${(((to - from) / by) * 10).toFixed(2)} 100`;
	});
	const read = (at: Ms) => {
		if (!volume) return '';
		const i = Math.floor((at - volume.from) / volume.step_ms);
		if (!(i in volume.other)) return '';
		const errors = volume.error[i];
		const all = volume.other[i] + volume.warn[i] + errors;
		return `${number(all)} lines${errors ? `, ${count(errors, 'error')}` : ''}`;
	};
</script>

<Axis {read}>
	<svg viewBox={frame} preserveAspectRatio="none" aria-hidden="true">
		{#if drawn}
			<path class="other" d={drawn.other} />
			<path class="warn" d={drawn.warn} />
			<path class="error" d={drawn.error} />
		{/if}
	</svg>
	{#if drawn && drawn.max > 1}<span class="m">{lines(drawn.max)}</span>{/if}
</Axis>

<style>
	svg {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		border-bottom: 1px solid var(--rule);
	}
	.other {
		fill: var(--ink);
		opacity: 0.24;
	}
	.warn {
		fill: var(--warn);
	}
	.error {
		fill: var(--bad);
	}
	span {
		position: absolute;
		top: 0;
		left: 0;
		padding-right: 4px;
		border-radius: 0 0 4px 0;
		background: var(--bg);
		color: var(--mute);
		font-size: 11px;
		line-height: 14px;
		pointer-events: none;
	}
</style>
