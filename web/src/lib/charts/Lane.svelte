<!--
	One measure over the window: a line, or two of a kind, on the shared axis. Its paths are drawn
	once, on the grid the values came on; moving or stretching the window only moves the frame
	the browser shows them through, so a drag redraws nothing.
-->
<script lang="ts">
	import { say } from '#lib/derive/format.ts';
	import { at as valueAt, extent, usual, type Grid, type Values } from '#lib/derive/grid.ts';
	import Axis from '#lib/time/Axis.svelte';
	import { time } from '#lib/time/time.svelte.ts';
	import type { Ms } from '#lib/wire/model.ts';
	import { area, path, reach, spell, type Metric } from './scale.ts';

	interface Line {
		values: Values;
		/** the newest reading, which the grid does not have yet */
		now?: number | null;
		failing?: readonly (readonly [Ms, Ms])[];
	}

	let {
		label,
		metric,
		grid,
		lines,
		top = null,
		least = 0,
		limit = null,
		read
	}: {
		label: string;
		metric: Metric;
		grid: Grid | null;
		lines: readonly Line[];
		/** the most its axis reaches, for one that shares it with others */
		top?: number | null;
		/** what its axis reaches at least */
		least?: number;
		/** a value worth marking across it */
		limit?: number | null;
		/** what to say at a moment, when a bare number would not do */
		read?: (at: Ms) => string;
	} = $props();

	/** units to a step of the grid, and to the height: fine enough that rounding does not show */
	const X = 10;
	const Y = 1000;
	/** room for the width of a line at the very top */
	const TOP = 25;

	/** measured in rare spikes over a low rest: an axis that reached them would show nothing else */
	const spiky = $derived(metric === 'latency' || metric === 'net' || metric === 'io');
	const most = $derived.by(() => {
		if (top !== null) return top;
		if (!grid) return least;
		const { from, to, live } = time.window;
		const highest = lines.map(({ values, now }) =>
			spiky
				? (usual(grid, values, from, to) ?? 0) * 1.15
				: Math.max(extent(grid, values, from, to)?.[1] ?? 0, live ? (now ?? 0) : 0)
		);
		return Math.max(least, ...highest);
	});
	const max = $derived(top ?? reach(metric, most));
	const y = $derived((v: number) => Y - (Math.min(v, max) / max) * (Y - TOP));

	/** the line, carried on to now, where the last step of the grid does not reach */
	const drawn = $derived(
		lines.map(({ values, now }) => {
			const known = now != null && values.at(-1) != null;
			return known ? [...values, now] : values;
		})
	);
	const paths = $derived(drawn.map((v) => path(v, (i) => i * X, y)));
	const fill = $derived(drawn.length ? area(drawn[0], (i) => i * X, y, Y) : '');
	const frame = $derived.by(() => {
		if (!grid) return `0 0 1 ${Y}`;
		const { from, to } = time.shown;
		const x = ((from - grid.from) / grid.step_ms) * X;
		return `${x.toFixed(2)} 0 ${(((to - from) / grid.step_ms) * X).toFixed(2)} ${Y}`;
	});
	const failing = $derived(
		grid
			? lines
					.flatMap((l) => l.failing ?? [])
					.map(([a, b]) => {
						const x = ((a - grid.from) / grid.step_ms) * X;
						const width = Math.max(1, ((b - a) / grid.step_ms) * X);
						return `M${x.toFixed(1)} 0h${width.toFixed(1)}V${Y}h${(-width).toFixed(1)}Z`;
					})
			: []
	);
	const empty = $derived(!paths.some(Boolean));

	const reading = (at: Ms) => {
		if (read) return read(at);
		if (!grid) return '';
		return lines.map((l) => say(spell[metric](valueAt(grid, l.values, at)))).join('  ');
	};
</script>

<Axis read={reading}>
	<div class="lane" role="img" aria-label={label}>
		<svg viewBox={frame} preserveAspectRatio="none" aria-hidden="true">
			{#if failing.length}<path class="failing" d={failing.join('')} />{/if}
			<path class="area" d={fill} />
			{#if limit !== null && limit < max && grid}
				<path class="limit" d="M-100000 {y(limit)}H100000" />
			{/if}
			{#each paths as d, i (i)}<path class="line" class:second={i > 0} {d} />{/each}
		</svg>
		{#if !empty}<span class="top m">{say(spell[metric](max))}</span>{/if}
	</div>
</Axis>

<style>
	.lane {
		position: absolute;
		inset: 0;
	}
	svg {
		position: absolute;
		inset: 8px 0 1px;
		width: 100%;
		height: calc(100% - 9px);
	}
	path {
		fill: none;
		vector-effect: non-scaling-stroke;
	}
	.line {
		stroke: var(--ink2);
		stroke-width: 1.5;
		stroke-linejoin: round;
		stroke-linecap: round;
	}
	.second {
		stroke: var(--mute);
		stroke-dasharray: 2 3;
	}
	.area {
		fill: var(--ink);
		opacity: 0.06;
	}
	.limit {
		stroke: var(--faint);
		stroke-width: 1;
		stroke-dasharray: 3 4;
	}
	.failing {
		fill: var(--bad);
		opacity: 0.22;
	}
	.top {
		position: absolute;
		top: 2px;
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
