<!-- The last lines of one machine or unit, up to the moment on screen, and the way to the rest. -->
<script lang="ts">
	import { history } from '#lib/data/history.svelte.ts';
	import Sheet from '#lib/ui/Sheet.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import Around from './Around.svelte';
	import { Feed } from './feed.svelte.ts';
	import { ALL, logsHref, type Filter } from './filter.ts';
	import Line, { ROW } from './Line.svelte';
	import { unitName } from './names.ts';
	import { fold, records, type Record } from './records.ts';

	let { of }: { of: Partial<Filter> } = $props();

	const filter = $derived<Filter>({ ...ALL, ...of, until: history.at });
	const feed = new Feed(() => filter, { page: 60 });
	const most = $derived(viewport.phone ? 6 : 9);
	const rows = $derived(fold(records(feed.lines)).slice(0, most));
	const height = $derived(most * (viewport.phone ? ROW.short : ROW.desk));
	let opened = $state.raw<Record | null>(null);
</script>

<section>
	<div class="bar">
		<h2>Log</h2>
		<a href={logsHref(of)}>Open in logs</a>
	</div>
	<div class="rows" style:height="{height}px">
		{#each rows as record (record.id)}
			<Line {record} machine={false} unit={!of.unit} open={(r) => (opened = r)} />
		{:else}
			{#if feed.status === 'failed'}<p>{feed.why}</p>
			{:else if feed.status !== 'asking'}<p>Nothing was logged.</p>{/if}
		{/each}
	</div>
</section>

{#if opened}
	{@const record = opened}
	<Sheet
		label="Log line"
		title={unitName(record.line.unit)}
		tall={viewport.phone}
		close={() => (opened = null)}
	>
		{#snippet children()}<div class="line"><Around {record} /></div>{/snippet}
	</Sheet>
{/if}

<style>
	section {
		margin-top: 16px;
	}
	.rows {
		margin: 0 -10px;
		overflow: hidden;
	}
	p {
		padding: 6px 10px;
		color: var(--mute);
		font-size: 13px;
	}
	.line {
		max-height: 72vh;
		padding: 20px 24px;
		overflow: auto;
		overscroll-behavior: contain;
	}
	@media (max-width: 760px) {
		.rows {
			margin: 0 calc(-1 * var(--pad));
		}
		p {
			padding: 6px 16px;
			font-size: 15px;
		}
		.line {
			max-height: none;
			padding: 0;
			overflow: visible;
		}
	}
</style>
