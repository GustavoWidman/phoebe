<!--
	A service's checks over the window, in as many blocks as fit: low and quiet where all of
	them passed, taller and in color where some did not, a thread where nothing was measured.
-->
<script lang="ts">
	import type { Grid, Values } from '#lib/derive/grid.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import { blocks } from './blocks.ts';

	let { grid, values }: { grid: Grid | null; values: Values | null } = $props();

	const PATHS = { ok: '', warn: '', bad: '', none: '' };
	const drawn = $derived(grid && values ? blocks(values, grid.step_ms) : PATHS);
	const frame = $derived.by(() => {
		if (!grid) return '0 0 1 100';
		const { from, to } = time.shown;
		// a value stands for the step that ends on it
		const x = ((from - grid.from) / grid.step_ms + 1) * 10;
		return `${x.toFixed(2)} 0 ${(((to - from) / grid.step_ms) * 10).toFixed(2)} 100`;
	});
</script>

<svg viewBox={frame} preserveAspectRatio="none" aria-hidden="true">
	<path class="none" d={drawn.none} />
	<path class="ok" d={drawn.ok} />
	<path class="warn" d={drawn.warn} />
	<path class="bad" d={drawn.bad} />
</svg>

<style>
	svg {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
	}
	.ok {
		fill: var(--ink);
		opacity: 0.2;
	}
	.none {
		fill: var(--faint);
	}
	.warn {
		fill: var(--warn);
	}
	.bad {
		fill: var(--bad);
	}
</style>
