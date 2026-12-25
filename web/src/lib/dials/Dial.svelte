<!--
	A reading on three quarters of a turn. The thick arc is the reading; the hairline inside it is
	the ground it covered over the window on screen; a notch marks where it becomes worth a look.
	In the past, a tick outside shows where it stands now.
-->
<script lang="ts">
	import type { Quantity } from '#lib/derive/format.ts';
	import { say } from '#lib/derive/format.ts';
	import type { Health } from '#lib/derive/status.ts';

	let {
		label,
		turn,
		text,
		health = 'ok',
		limit = null,
		range = null,
		now = null,
		past = false,
		size = 'md'
	}: {
		label: string;
		/** the reading as a share of the turn, or null when it is not known */
		turn: number | null;
		text: Quantity;
		health?: Health;
		limit?: number | null;
		/** the least and the most over the window, as shares of the turn */
		range?: readonly [number, number] | null;
		/** where it stands now, while the reading is an earlier one */
		now?: number | null;
		past?: boolean;
		size?: 'sm' | 'md' | 'lg';
	} = $props();

	const arc = (r: number) => {
		const p = r * Math.SQRT1_2;
		return `M${50 - p} ${50 + p}A${r} ${r} 0 1 1 ${50 + p} ${50 + p}`;
	};
	const OUTER = arc(43);
	const INNER = arc(35.5);
	const fit = (v: number) => Math.max(0, Math.min(1, v));
	const share = (v: number) => (fit(v) * 100).toFixed(1);
	const angle = (v: number) => (fit(v) * 270 - 135).toFixed(1);
	const band = $derived(
		range ? `0 ${share(range[0])} ${Math.max(0.6, +share(range[1]) - +share(range[0]))} 101` : null
	);
</script>

<div
	class="dial {size}"
	role="img"
	aria-label="{label} {say(text)}"
	data-health={health}
	class:past
	class:unknown={turn === null}
>
	<svg viewBox="0 0 100 100" aria-hidden="true">
		<path class="track" d={OUTER} />
		{#if band}<path class="band" d={INNER} pathLength="100" stroke-dasharray={band} />{/if}
		{#if turn !== null}
			<path class="value" d={OUTER} pathLength="100" stroke-dasharray="{share(turn)} 101" />
		{/if}
		{#if limit !== null}
			<path class="limit" d="M50 2V12" transform="rotate({angle(limit)} 50 50)" />
		{/if}
		{#if past && now !== null}
			<path class="now" d="M50 1V11" transform="rotate({angle(now)} 50 50)" />
		{/if}
	</svg>
	<span class="number m">
		{text[0]}{#if text[1]}<small>{text[1]}</small>{/if}
	</span>
	{#if size !== 'sm'}<span class="label">{label}</span>{/if}
</div>

<style>
	.dial {
		position: relative;
		width: var(--d, 78px);
		height: var(--d, 78px);
		flex: none;
	}
	.sm {
		--d: 52px;
	}
	.lg {
		--d: 92px;
	}
	svg {
		width: 100%;
		height: 100%;
	}
	path {
		fill: none;
	}
	.track {
		stroke: var(--rule2);
		stroke-width: 6;
	}
	.value {
		stroke: var(--ink);
		stroke-width: 6;
		transition: stroke-dasharray 0.5s var(--e);
	}
	.band {
		stroke: var(--mute);
		stroke-width: 1.5;
	}
	.limit {
		stroke: var(--bg);
		stroke-width: 2;
	}
	.now {
		stroke: var(--ink);
		stroke-width: 2;
	}
	[data-health='warn'] .value {
		stroke: var(--warn);
	}
	[data-health='bad'] .value {
		stroke: var(--bad);
	}
	/* an earlier reading is violet whatever it says: it is not how things are */
	.past .value {
		stroke: var(--acc);
		transition: none;
	}
	.number {
		position: absolute;
		inset: 0 0 2px;
		display: flex;
		align-items: center;
		justify-content: center;
		font-size: 17px;
		font-weight: 500;
		letter-spacing: -0.03em;
	}
	.number small {
		color: var(--mute);
		font-size: 11px;
		font-weight: 400;
		letter-spacing: 0;
	}
	.sm .number {
		font-size: 14px;
	}
	.sm .number small {
		display: none;
	}
	.lg .number {
		font-size: 20px;
	}
	.lg .number small {
		font-size: 12px;
	}
	.unknown .number {
		color: var(--mute);
	}
	.label {
		position: absolute;
		inset: auto 0 0;
		color: var(--mute);
		font-size: 12px;
		line-height: 15px;
		text-align: center;
	}
</style>
