<!--
	Anything drawn over the window: what is given, under the playhead, the pointer's line and the
	span being marked out, which are the same on every axis on screen. What comes after the
	moment is dimmed: it had not happened yet.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Ms } from '#lib/wire/model.ts';
	import { works } from './gestures.ts';
	import { time } from './time.svelte.ts';

	let {
		children,
		read,
		still = false
	}: {
		children?: Snippet;
		/** what stands at a moment, said beside the pointer's line */
		read?: (at: Ms) => string;
		/** shows the time and is not worked: something above it takes the pointer */
		still?: boolean;
	} = $props();

	const attach = $derived(still ? undefined : works('mark'));
	const place = (at: Ms) => {
		const { from, to } = time.shown;
		return Math.max(-0.01, Math.min(1.01, (at - from) / (to - from)));
	};
	const shift = (at: Ms) => `translateX(${(place(at) * 100).toFixed(3)}%)`;
	const hover = $derived(time.held ? null : time.hover);
</script>

<div class="axis" class:still {@attach attach}>
	{@render children?.()}
	<div class="over" aria-hidden="true">
		{#if time.past !== null}
			<i class="after" style:transform={shift(time.shown.at)}></i>
			<i class="head" style:transform={shift(time.shown.at)}></i>
		{/if}
		{#if time.marked}
			<i
				class="marked"
				style:left="{place(time.marked.from) * 100}%"
				style:width="{(place(time.marked.to) - place(time.marked.from)) * 100}%"
			></i>
		{/if}
		{#if hover !== null}<i class="line" style:transform={shift(hover)}></i>{/if}
	</div>
	{#if hover !== null && read}
		{@const at = place(hover)}
		<span class="tip m" class:flip={at > 0.8} style:left="{at * 100}%">{read(hover)}</span>
	{/if}
</div>

<style>
	.axis {
		position: relative;
		min-width: 0;
		height: 100%;
		cursor: crosshair;
		touch-action: pan-y;
		user-select: none;
		-webkit-user-select: none;
	}
	.still {
		pointer-events: none;
	}
	.over {
		position: absolute;
		inset: 0;
		overflow: hidden;
		pointer-events: none;
	}
	i {
		position: absolute;
		inset: 0;
	}
	.after {
		background: var(--veil);
	}
	.head {
		border-left: 1.5px solid var(--acc);
	}
	.line {
		border-left: 1px solid var(--ink2);
	}
	.marked {
		right: auto;
		background: var(--acc-w);
		border: 1px solid var(--acc);
		border-width: 0 1px;
	}
	.tip {
		position: absolute;
		top: 4px;
		margin-left: 6px;
		padding: 0 4px;
		border: 1px solid var(--rule);
		border-radius: 4px;
		background: var(--bg2);
		font-size: 11px;
		line-height: 17px;
		white-space: pre;
		pointer-events: none;
		z-index: 2;
	}
	.flip {
		margin-left: 0;
		transform: translateX(calc(-100% - 6px));
	}
</style>
