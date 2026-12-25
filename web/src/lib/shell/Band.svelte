<!-- The time, on the columns every screen of the desktop lines up on: clock, timeline, controls. -->
<script lang="ts">
	import Range from '#lib/time/Range.svelte';
	import Timeline from '#lib/time/Timeline.svelte';
	import { steps, visit } from '#lib/time/steps.svelte.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import Clock from './Clock.svelte';

	const home = $derived(time.past === null && time.window.live && time.length !== null);
</script>

<section aria-label="Time">
	<Clock />
	<Timeline />
	<div class="controls">
		<Range />
		<div>
			<button
				class="icon"
				type="button"
				aria-label="Earlier event"
				title="Earlier event  ["
				disabled={!steps.earlier}
				onclick={() => visit(steps.earlier)}
			>
				<Icon name="left" size={18} />
			</button>
			<button
				class="icon"
				type="button"
				aria-label="Later event"
				title="Later event  ]"
				disabled={!steps.later}
				onclick={() => visit(steps.later)}
			>
				<Icon name="right" size={18} />
			</button>
			<button class="now" type="button" title="Back to now  Esc" disabled={home} onclick={time.now}>
				Back to now
			</button>
		</div>
	</div>
</section>

<style>
	section {
		display: grid;
		grid-template-columns: var(--gutter) minmax(0, 1fr) var(--aside);
		column-gap: var(--gap);
		align-items: center;
		height: 84px;
		padding: 0 var(--pad);
		border: 1px solid var(--rule);
		border-width: 1px 0;
		background: var(--panel);
		flex: none;
		/* as wide as the screens below it, where their scrollbar takes room */
		overflow: hidden;
		scrollbar-gutter: stable;
		scrollbar-width: thin;
	}
	.controls {
		display: grid;
		gap: 6px;
		justify-items: end;
	}
	.controls > div {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.now {
		height: 28px;
		margin-left: 6px;
		padding: 0 12px;
		border: 1px solid transparent;
		border-radius: 8px;
		background: var(--acc);
		color: var(--acc-ink);
		font-size: 13px;
		font-weight: 500;
		transition: transform 0.12s var(--e);
	}
	.now:not(:disabled):active {
		transform: scale(0.97);
	}
	.now:disabled {
		border-color: var(--rule);
		background: none;
		color: var(--faint);
	}
</style>
