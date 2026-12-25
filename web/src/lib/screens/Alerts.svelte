<!--
	What fires at the moment on screen, and what else did over the last month: one row for each
	time something went wrong.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import Bar from '#lib/alerts/Bar.svelte';
	import Track from '#lib/charts/Track.svelte';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { count, dayName, dur, hm, sameDay, when } from '#lib/derive/format.ts';
	import { incidents, repeats, type Incident } from '#lib/derive/incidents.ts';
	import { alertTitle, endOf, gravity } from '#lib/derive/status.ts';
	import { router } from '#lib/router.svelte.ts';
	import Range from '#lib/time/Range.svelte';
	import { HOME, LENGTHS, time } from '#lib/time/time.svelte.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Title from '#lib/ui/Title.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';

	const all = $derived(incidents(history.alerts, clock.minute));
	const past = $derived(time.past);
	const fired = (i: Incident) =>
		past === null ? i.to === null : i.from <= past && (i.to ?? Infinity) > past;
	const firing = $derived(all.filter(fired));
	const rest = $derived(all.filter((i) => !fired(i)).sort((a, b) => b.from - a.from));
	const others = $derived(repeats(rest));
	const last = $derived(
		Math.max(...rest.map((i) => i.to ?? Infinity).filter((to) => to <= (past ?? Infinity)))
	);

	// the axis reaches as far back as the list does
	onMount(() => {
		const { past, length } = time;
		if (past !== null || !length) return;
		const wide = LENGTHS[length] >= LENGTHS['30d'];
		const opened = router.nav.how === 'load';
		// a range the app opened with is the one this screen left in the address
		if (wide && !opened) return;
		const back = wide ? () => time.over(HOME, false) : time.keep();
		if (!wide) time.over('30d', !opened);
		return () => {
			if (time.past === null && time.length === '30d') back();
		};
	});

	const title = $derived.by(() => {
		const { length } = firing;
		if (past === null) return length ? `${count(length, 'alert')} firing` : 'Nothing is firing';
		if (!length) return 'Nothing was firing';
		return `${count(length, 'alert')} ${length === 1 ? 'was' : 'were'} firing`;
	});
	const health = (i: Incident) => gravity(i.lead, ...i.rest);
	/** when the alerts that led fired, then all of it */
	const spans = (times: Incident[]) => ({
		lead: times.map((i) => [i.lead.starts_at, endOf(i.lead, clock.minute)] as const),
		all: times.map((i) => [i.from, i.to ?? clock.minute] as const)
	});
	const lasted = (times: Incident[]) =>
		dur(times.reduce((sum, i) => sum + (i.to ?? clock.minute) - i.from, 0));
	const where = (i: Incident) =>
		i.lead.machine && !alertTitle(i.lead).includes(i.lead.machine) ? i.lead.machine : null;
</script>

{#snippet row(times: Incident[])}
	{@const [i] = times}
	<Track short>
		{#snippet name()}
			<Glyph is={health(i)} />
			<span class="said">
				<a class="link ell" href="/alerts/{i.lead.id}" title={alertTitle(i.lead)}>
					{alertTitle(i.lead)}
				</a>
				{#if times.length > 1}<span class="mute">×{times.length}</span>{/if}
				{#if viewport.phone && where(i)}<span class="mute">{where(i)}</span>{/if}
			</span>
			{#if viewport.phone}<time class="m">{hm(i.from)}</time>{/if}
		{/snippet}
		<Bar {...spans(times)} health={health(i)} />
		{#snippet after()}
			<span class="m">{hm(i.from)}</span>
			{#if where(i)}on {where(i)},{/if}
			{lasted(times)}{#if times.length > 1}{' '}in all{:else if i.rest.length}, {count(
					i.rest.length + 1,
					'alert'
				)}{/if}
		{/snippet}
	</Track>
{/snippet}

<div class="page">
	<Title health={firing.length ? health(firing[0]) : 'ok'} {title}>
		{#if !firing.length && last > 0}The last one ended {when(
				last,
				clock.minute
			)}{:else if firing.length}since {when(
				Math.min(...firing.map((i) => i.from)),
				clock.minute
			)}{/if}
	</Title>

	{#each firing as i (i.lead.id + i.from)}{@render row([i])}{/each}

	<div class="bar">
		<h2>Last 30 days</h2>
		{#if viewport.phone}<Range />{/if}
	</div>
	{#each others as times, n (times[0].lead.id + times[0].from)}
		{@const { from } = times[0]}
		{#if !others[n - 1] || !sameDay(from, others[n - 1][0].from)}
			<h3>{dayName(from, clock.minute)}</h3>
		{/if}
		{@render row(times)}
	{:else}
		{#if history.month?.value}<p class="mute">Nothing fired.</p>{:else if history.month?.failed}<p
				class="mute"
			>
				{history.month.failed}
			</p>{/if}
	{/each}
</div>

<style>
	a {
		font-weight: 500;
	}
	/* one line of whole words: what does not fit it beside the title is on the alert's screen */
	.said {
		display: flex;
		flex-wrap: wrap;
		column-gap: 8px;
		min-width: 0;
		height: 1.45em;
		overflow: hidden;
	}
	h3 {
		padding: 16px 0 6px;
		color: var(--mute);
		font-size: 13px;
		font-weight: 500;
	}
	.bar {
		margin-top: 16px;
	}
	time {
		margin-left: auto;
		color: var(--mute);
		font-size: 13px;
	}
</style>
