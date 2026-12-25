<!-- The moment on screen, and how far it is from now. -->
<script lang="ts">
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { day, dur, hms, sameDay } from '#lib/derive/format.ts';
	import { time } from '#lib/time/time.svelte.ts';

	let { small = false }: { small?: boolean } = $props();

	const past = $derived(time.past !== null);
	const lost = $derived(!past && fleet.freshness === 'lost');
	const at = $derived(past ? time.shown.at : lost ? fleet.pulse.at : clock.now);
	const say = $derived.by(() => {
		if (past) {
			const before = `${dur(clock.now - time.shown.at)} ago`;
			return sameDay(time.shown.at, clock.now) ? before : `${day(time.shown.at)}, ${before}`;
		}
		if (lost) return `No answer for ${dur(clock.now - fleet.pulse.at)}`;
		return fleet.freshness === 'live' ? 'Now' : '';
	});
</script>

{#if small}
	<time class="m small" class:past class:lost datetime={new Date(at).toISOString()}>{hms(at)}</time>
{:else}
	<div class="clock" class:past class:lost>
		<time class="m" datetime={new Date(at).toISOString()}>{hms(at)}</time>
		<span>{say}</span>
	</div>
{/if}

<style>
	.clock time {
		display: block;
		font-size: 24px;
		line-height: 30px;
		letter-spacing: -0.02em;
	}
	span {
		display: block;
		height: 20px;
		color: var(--mute);
		font-size: 13px;
		line-height: 20px;
		white-space: nowrap;
	}
	.small {
		color: var(--mute);
		font-size: 13px;
	}
	.past,
	.past span {
		color: var(--acc);
	}
	.lost,
	.lost span {
		color: var(--warn-ink);
	}
</style>
