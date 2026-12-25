<!-- What fires, and what did over the last month: one row for each time something went wrong. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Bar from '#lib/alerts/Bar.svelte';
	import Track from '#lib/charts/Track.svelte';
	import { Ask } from '#lib/data/ask.svelte.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { alertsUrl } from '#lib/data/http.ts';
	import { count, dayName, dur, hm, sameDay, when } from '#lib/derive/format.ts';
	import { incidents, repeats, type Incident } from '#lib/derive/incidents.ts';
	import { alertTitle, endOf, gravity } from '#lib/derive/status.ts';
	import Range from '#lib/time/Range.svelte';
	import { LENGTHS, time } from '#lib/time/time.svelte.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Title from '#lib/ui/Title.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import { parseAlerts } from '#lib/wire/parse.ts';

	const month = new Ask(() => alertsUrl('30d'), parseAlerts, { every: () => 60_000 });
	const all = $derived.by(() => {
		const known = new Set(fleet.alerts.map((a) => a.id));
		const older = (month.value ?? []).filter((a) => !known.has(a.id));
		return incidents([...fleet.alerts, ...older], clock.minute);
	});
	const firing = $derived(all.filter((i) => i.to === null));
	const over = $derived(repeats(all.filter((i) => i.to !== null)));

	// the axis reaches as far back as the list does
	onMount(() => {
		const { past, length } = time;
		if (past !== null || !length || LENGTHS[length] >= LENGTHS['30d']) return;
		const back = time.keep();
		time.over('30d');
		return () => {
			if (time.past === null && time.length === '30d') back();
		};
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
	<Title
		health={firing.length ? health(firing[0]) : 'ok'}
		title={firing.length ? `${count(firing.length, 'alert')} firing` : 'Nothing is firing'}
	>
		{#if !firing.length && over.length}The last one ended {when(
				over[0][0].to!,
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
	{#each over as times, n (times[0].lead.id + times[0].from)}
		{@const { from } = times[0]}
		{#if !over[n - 1] || !sameDay(from, over[n - 1][0].from)}
			<h3>{dayName(from, clock.minute)}</h3>
		{/if}
		{@render row(times)}
	{:else}
		{#if month.value}<p class="mute">Nothing fired.</p>{:else if month.failed}<p class="mute">
				{month.failed}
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
