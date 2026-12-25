<!--
	The window at a glance: how hard the servers worked, what went wrong marked under it, and the
	playhead one drags to be at another moment.
-->
<script lang="ts">
	import { MINUTE, when } from '#lib/derive/format.ts';
	import { during } from '#lib/derive/moments.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { area, path, ticks as ticksOf } from '#lib/charts/scale.ts';
	import { works } from './gestures.ts';
	import { time } from './time.svelte.ts';

	let width = $state(0);

	const place = (at: number) => {
		const { from, to } = time.shown;
		return (at - from) / (to - from);
	};

	/** what the servers' processors did together, as a root mean square, which lets a busy one show */
	const wave = $derived.by(() => {
		const t = history.trends;
		if (!t) return null;
		const servers = t.machines.filter((m) => fleet.machineBy.get(m.name)?.always_on !== false);
		const values = Array.from({ length: t.points }, (_, i) => {
			let sum = 0;
			let count = 0;
			for (const m of servers) {
				const v = m.cpu[i];
				if (v == null) continue;
				sum += v * v;
				count++;
			}
			return count ? Math.sqrt(sum / count) : null;
		});
		const last = values.findLast((v) => v !== null);
		// carried on over the step that is not measured yet
		return { grid: t, values: last == null ? values : [...values, last] };
	});
	const y = (v: number) => 1000 - Math.min(1, v / 0.85) * 1000;
	const line = $derived(wave ? path(wave.values, (i) => i * 10, y) : '');
	const under = $derived(wave ? area(wave.values, (i) => i * 10, y, 1000) : '');
	const frame = $derived.by(() => {
		if (!wave) return '0 0 1 1000';
		const { from, to } = time.shown;
		const { grid } = wave;
		return `${(((from - grid.from) / grid.step_ms) * 10).toFixed(2)} 0 ${(((to - from) / grid.step_ms) * 10).toFixed(2)} 1000`;
	});

	const ticks = $derived.by(() => {
		const { from, to } = time.shown;
		const apart = width < 500 ? 58 : 84;
		return ticksOf(from, to, Math.max(2, Math.floor((width || 800) / apart))).filter((t) => {
			const x = place(t.at) * width;
			return x > 2 && x < width - 40;
		});
	});

	const now = $derived(clock.minute + MINUTE);
	const marks = $derived(
		history.moments
			.map((m) => {
				const from = Math.max(0, place(m.from));
				const to = Math.min(1, place(m.to ?? now));
				return { m, from, width: Math.max(0.004, to - from) };
			})
			.filter(({ from, width: w }) => from < 1 && from + w > 0)
			.sort((a, b) => ORDER[a.m.health] - ORDER[b.m.health])
	);
	/** the graver is drawn over the lighter */
	const ORDER = { note: 0, warn: 1, bad: 2 };

	const hover = $derived(time.held ? null : time.hover);
	const said = $derived.by(() => {
		if (hover === null) return null;
		const m = during(history.moments, hover);
		return `${when(hover, clock.minute)}${m ? `  ${m.title}` : ''}`;
	});

	function key(e: KeyboardEvent) {
		const step = (time.window.to - time.window.from) / 48;
		const by = { ArrowLeft: -step, ArrowRight: step, PageDown: -6 * step, PageUp: 6 * step }[e.key];
		if (by !== undefined) {
			e.preventDefault();
			time.to(time.moment + by);
		} else if (e.key === 'End') time.now();
		else if (e.key === 'Home') time.to(time.window.from);
	}
</script>

<div
	class="timeline"
	role="slider"
	tabindex="0"
	aria-label="Moment shown"
	aria-valuemin={time.window.from}
	aria-valuemax={time.window.to}
	aria-valuenow={time.moment}
	aria-valuetext={time.past === null ? 'now' : when(time.past, clock.minute)}
	bind:clientWidth={width}
	onkeydown={key}
	{@attach works('scrub')}
>
	{#each ticks as t (t.at)}
		<span class="tick m" style:left="{place(t.at) * 100}%">{t.say}</span>
	{/each}
	<svg viewBox={frame} preserveAspectRatio="none" aria-hidden="true">
		<path class="area" d={under} /><path class="line" d={line} />
	</svg>
	<div class="marks">
		{#each marks as { m, from, width: w } (m.key)}
			<i data-is={m.health} style:left="{from * 100}%" style:width="{w * 100}%"></i>
		{/each}
	</div>
	{#if hover !== null}<i class="pointer" style:left="{place(hover) * 100}%"></i>{/if}
	<i class="head" class:live={time.past === null} style:left="{place(time.shown.at) * 100}%"></i>
	{#if said && hover !== null}
		{@const at = place(hover)}
		<span class="tip m" class:flip={at > 0.7} style:left="{at * 100}%">{said}</span>
	{/if}
</div>

<style>
	.timeline {
		position: relative;
		height: 66px;
		cursor: ew-resize;
		touch-action: none;
		user-select: none;
		-webkit-user-select: none;
		-webkit-touch-callout: none;
	}
	.tick {
		position: absolute;
		top: 0;
		bottom: 9px;
		padding-left: 4px;
		border-left: 1px solid var(--rule);
		color: var(--mute);
		font-size: 11px;
		line-height: 15px;
		white-space: nowrap;
	}
	svg {
		position: absolute;
		inset: 17px 0 9px;
		width: 100%;
		height: calc(100% - 26px);
	}
	path {
		fill: none;
		vector-effect: non-scaling-stroke;
	}
	.area {
		fill: var(--ink);
		opacity: 0.12;
	}
	.line {
		stroke: var(--mute);
		stroke-width: 1;
	}
	.marks {
		position: absolute;
		inset: auto 0 0;
		height: 6px;
		border-radius: 2px;
		background: var(--bg2);
		overflow: hidden;
	}
	.marks i {
		position: absolute;
		top: 0;
		bottom: 0;
	}
	.marks [data-is='note'] {
		top: 3px;
		background: var(--mute);
	}
	.marks [data-is='warn'] {
		background: var(--warn);
	}
	.marks [data-is='bad'] {
		background: var(--bad);
	}
	.head,
	.pointer {
		position: absolute;
		top: 0;
		bottom: 0;
		pointer-events: none;
	}
	.pointer {
		border-left: 1px solid var(--ink2);
	}
	.head {
		width: 2px;
		margin-left: -1px;
		background: var(--acc);
	}
	/* the handle, a full moon to take hold of */
	.head::before {
		content: '';
		position: absolute;
		left: -4px;
		top: -2px;
		width: 10px;
		height: 10px;
		border-radius: 999px;
		background: var(--acc);
	}
	.tip {
		position: absolute;
		bottom: 10px;
		margin-left: 6px;
		padding: 0 4px;
		border: 1px solid var(--rule);
		border-radius: 4px;
		background: var(--bg2);
		font-size: 11px;
		line-height: 17px;
		white-space: pre;
		pointer-events: none;
	}
	.flip {
		margin-left: 0;
		transform: translateX(calc(-100% - 6px));
	}
	@media (max-width: 760px) {
		.timeline {
			height: 50px;
		}
		svg {
			inset: 15px 0 8px;
			height: calc(100% - 23px);
		}
		/* a finger lands above and below the drawing too */
		.timeline::before {
			content: '';
			position: absolute;
			inset: -8px -8px 0;
		}
	}
</style>
