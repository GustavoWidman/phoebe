<!--
	The bottom of the phone, under the thumb: the timeline, the tabs and, in the past, what
	moment it is, the ones around it and the way back to now.
-->
<script lang="ts">
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { day, dur, hms, sameDay } from '#lib/derive/format.ts';
	import { router } from '#lib/router.svelte.ts';
	import Timeline from '#lib/time/Timeline.svelte';
	import { steps, visit } from '#lib/time/steps.svelte.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import { TABS } from './nav.ts';

	let { find }: { find: () => void } = $props();

	const past = $derived(time.past !== null);
	/** the pill keeps its last words while it leaves */
	let at = $state(0);
	let say = $state('');
	$effect.pre(() => {
		if (time.past === null) return;
		at = time.shown.at;
		const before = `${dur(clock.minute - at)} ago`;
		say = steps.here?.title ?? (sameDay(at, clock.minute) ? before : `${day(at)}, ${before}`);
	});

	const again = (e: MouseEvent, href: string) => {
		// a tab one is on takes one to its top
		if (location.pathname !== href) return;
		e.preventDefault();
		scrollTo({ top: 0, behavior: 'smooth' });
	};
</script>

<div class="dock">
	<div class="pill" class:on={past} inert={!past}>
		<button
			type="button"
			aria-label="Earlier event"
			disabled={!steps.earlier}
			onclick={() => visit(steps.earlier)}
		>
			<Icon name="left" size={22} />
		</button>
		<div class="moment">
			<b class="m">{hms(at)}</b>
			<span class="ell">{say}</span>
		</div>
		<button
			type="button"
			aria-label="Later event"
			disabled={!steps.later}
			onclick={() => visit(steps.later)}
		>
			<Icon name="right" size={22} />
		</button>
		<button class="now" type="button" onclick={time.now}>Now</button>
	</div>
	<Timeline />
	<nav aria-label="Main">
		{#each TABS as tab (tab.href)}
			<a
				href={tab.href}
				aria-current={tab.has.includes(router.route.screen) ? 'page' : undefined}
				onclick={(e) => again(e, tab.href)}
			>
				<i>
					<Icon name={tab.icon} size={24} />
					{#if tab.href === '/alerts' && fleet.firing.length}<b class="m">
							{fleet.firing.length}
						</b>{/if}
				</i>
				<span>{tab.say}</span>
			</a>
		{/each}
		<button type="button" onclick={find}>
			<i><Icon name="search" size={24} /></i><span>Go to</span>
		</button>
	</nav>
</div>

<style>
	.dock {
		position: fixed;
		inset: auto 0 0;
		z-index: 5;
		padding: 4px 16px max(env(safe-area-inset-bottom), 8px);
		border-top: 1px solid var(--rule);
		background: var(--panel);
	}
	nav {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		height: 52px;
	}
	nav > * {
		display: grid;
		justify-items: center;
		align-content: center;
		gap: 2px;
		color: var(--mute);
	}
	nav [aria-current] {
		color: var(--ink);
	}
	nav i {
		position: relative;
		transition: transform 0.12s var(--e);
	}
	nav > :active i {
		transform: scale(0.9);
	}
	nav span {
		font-size: 11px;
		font-weight: 500;
		line-height: 13px;
	}
	nav b {
		position: absolute;
		left: 14px;
		top: -4px;
		min-width: 16px;
		padding: 0 4px;
		border-radius: 999px;
		background: var(--bad);
		color: var(--bg);
		font-size: 11px;
		font-style: normal;
		font-weight: 600;
		line-height: 16px;
		text-align: center;
	}
	.pill {
		position: absolute;
		inset: auto 10px calc(100% + 8px);
		display: grid;
		grid-template-columns: 44px minmax(0, 1fr) 44px auto;
		align-items: center;
		height: 56px;
		padding: 0 6px 0 4px;
		border-radius: 16px;
		background: var(--acc);
		color: var(--acc-ink);
		opacity: 0;
		visibility: hidden;
		transform: translateY(16px);
		transition:
			transform 0.28s var(--e),
			opacity 0.16s,
			visibility 0s 0.28s;
	}
	.on {
		opacity: 1;
		visibility: visible;
		transform: none;
		transition:
			transform 0.28s var(--e),
			opacity 0.16s;
	}
	.pill button {
		display: grid;
		place-items: center;
		height: 44px;
	}
	.pill button:disabled {
		opacity: 0.35;
	}
	.moment {
		display: grid;
		justify-items: center;
		min-width: 0;
	}
	.moment b {
		font-size: 20px;
		font-weight: 500;
		line-height: 24px;
		letter-spacing: -0.02em;
	}
	.moment span {
		max-width: 100%;
		font-size: 12px;
		font-weight: 500;
		line-height: 16px;
	}
	.pill .now {
		padding: 0 20px;
		border-radius: 12px;
		background: var(--acc-ink);
		color: var(--acc);
		font-size: 15px;
		font-weight: 600;
	}
</style>
