<!-- What happened in the window, newest first; each takes the reader to its moment. -->
<script lang="ts">
	import { clock } from '#lib/data/clock.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { dayName, hm, sameDay } from '#lib/derive/format.ts';
	import type { Moment } from '#lib/derive/moments.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import { visit } from './steps.svelte.ts';
	import { time } from './time.svelte.ts';

	let { of = () => true, most = 14 }: { of?: (m: Moment) => boolean; most?: number } = $props();

	let all = $state(false);
	const list = $derived(
		history.moments.filter(
			(m) => m.from <= time.window.to && (m.to ?? clock.minute) >= time.window.from && of(m)
		)
	);
	const shown = $derived(all ? list : list.slice(0, most));
	const at = $derived(time.past);
	/** the day a moment is of, where the one before it was of another; today goes without */
	const heads = (m: Moment, before: Moment | undefined) =>
		sameDay(m.from, before?.from ?? clock.minute) ? null : dayName(m.from, clock.minute);
</script>

{#if !history.told}
	<!-- room for it, rather than a list that fills in as its parts arrive -->
	<div class="room" style:--rows={most}></div>
{:else if list.length}
	<ul>
		{#each shown as m, i (m.key)}
			{@const day = heads(m, shown[i - 1])}
			{#if day}<li class="day">{day}</li>{/if}
			<li>
				<button
					type="button"
					aria-current={at !== null && m.from <= at && (m.to ?? Infinity) >= at
						? 'time'
						: undefined}
					onclick={() => visit(m)}
				>
					<Glyph is={m.health} size={10} />
					<span class="ell">{m.title}</span>
					<time class="m">{hm(m.from)}</time>
					{#if m.say}<small class="ell">{m.say}</small>{/if}
				</button>
			</li>
		{/each}
	</ul>
	{#if list.length > shown.length}
		<button class="rest" type="button" onclick={() => (all = true)}>
			Show {list.length - shown.length} more
		</button>
	{/if}
{:else}
	<p class="mute">Nothing stood out.</p>
{/if}

<style>
	ul,
	.rest {
		margin: 0 -8px;
	}
	button {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto;
		column-gap: 10px;
		align-items: center;
		width: 100%;
		padding: 6px 8px;
		border-radius: 8px;
		font-size: 13px;
		line-height: 20px;
	}
	time {
		color: var(--mute);
		font-size: 12px;
	}
	small {
		grid-column: 2 / 4;
		color: var(--mute);
		font-size: 12px;
		line-height: 16px;
	}
	[aria-current] {
		background: var(--acc-w);
	}
	[aria-current] time {
		color: var(--acc);
	}
	.day {
		padding: 8px 8px 2px;
		color: var(--mute);
		font-size: 12px;
	}
	.rest {
		display: block;
		width: auto;
		padding-left: 28px;
		color: var(--mute);
	}
	@media (hover: hover) and (pointer: fine) {
		button:hover {
			background: var(--press);
		}
	}
	@media (max-width: 760px) {
		.room {
			height: calc(var(--rows) * 52px);
		}
		button {
			min-height: 52px;
			font-size: 15px;
		}
		time,
		small,
		.day {
			font-size: 13px;
			line-height: 18px;
		}
		button:active {
			background: var(--press);
		}
	}
</style>
