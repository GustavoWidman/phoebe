<!-- A line whole: its text, what the program said beside it, and what its unit wrote around it. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import { Ask } from '#lib/data/ask.svelte.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { count, dayName, hms } from '#lib/derive/format.ts';
	import { router } from '#lib/router.svelte.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import { parseLogContext } from '#lib/wire/parse.ts';
	import type { LogLine } from '#lib/wire/model.ts';
	import { aroundUrl, choose, logsHref, type Filter } from './filter.ts';
	import { unitName } from './names.ts';
	import type { Record } from './records.ts';
	import Text from './Text.svelte';

	let {
		record,
		marks = null,
		change
	}: {
		record: Record;
		marks?: RegExp | null;
		/** narrows the search this line was found by; without one, the log opens on a new one */
		change?: (by: (f: Filter) => Partial<Filter>) => void;
	} = $props();

	const line = $derived(record.line);
	const near = new Ask(() => aroundUrl(line, 10), parseLogContext);
	const text = $derived([line, ...record.more].map((l) => l.text).join('\n'));
	const last = $derived(record.folded[0]?.line.at);

	let copied = $state(false);
	let wait: ReturnType<typeof setTimeout>;
	onDestroy(() => clearTimeout(wait));
	async function copy() {
		try {
			await navigator.clipboard.writeText(text);
			copied = true;
			wait = setTimeout(() => (copied = false), 1600);
		} catch {}
	}
	function only() {
		if (change) change(() => ({ machine: [line.machine], unit: [line.unit] }));
		else router.open(logsHref({ machine: [line.machine], unit: [line.unit] }));
	}
	const hide = () => change?.((f) => ({ unit: choose(f.unit, line.unit, 'out') }));
	/** a moment, in the log around it */
	const go = () => time.to(line.at);
</script>

{#snippet beside(l: LogLine)}
	<li class:me={l.id === line.id}>
		<time>{hms(l.at)}</time><span><Text text={l.text} {marks} /></span>
	</li>
{/snippet}

<div class="around">
	<p class="when">
		<time class="m">{hms(line.at)}</time>
		<span>{dayName(line.at, clock.minute)}</span>
		{#if line.level === 'error' || line.level === 'warn'}
			<b class={line.level === 'error' ? 'is-bad' : 'is-warn'}>
				{line.level === 'error' ? 'Error' : 'Warning'}
			</b>
		{/if}
	</p>
	<p class="text m"><Text {text} {marks} /></p>
	<div class="acts">
		<button class="btn" type="button" onclick={go}>Go to this moment</button>
		<button class="btn" type="button" onclick={only}>Only this unit</button>
		{#if change}<button class="btn" type="button" onclick={hide}>Hide this unit</button>{/if}
		<button class="btn copy" type="button" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
	</div>
	<dl>
		<dt>Machine</dt>
		<dd><a class="link" href="/machines/{encodeURIComponent(line.machine)}">{line.machine}</a></dd>
		<dt>Unit</dt>
		<dd class="m">{line.unit}</dd>
		{#if record.folded.length}
			<dt>Repeats</dt>
			<dd>{count(record.folded.length + 1, 'time')} from {hms(line.at)} to {hms(last)}</dd>
		{/if}
		{#each line.fields ?? [] as [name, value], i (i)}
			<dt>{name}</dt>
			<dd class="m">{value}</dd>
		{/each}
	</dl>
	<h3>Around it in {unitName(line.unit)}</h3>
	<ol class="m">
		{#if near.value}
			{#each near.value.newer as l (l.id)}{@render beside(l)}{/each}
			{@render beside(near.value.line)}
			{#each near.value.older as l (l.id)}{@render beside(l)}{/each}
		{:else}
			{@render beside(line)}
			{#if near.failed}<li class="failed">{near.failed}</li>{/if}
		{/if}
	</ol>
</div>

<style>
	.around {
		display: grid;
		gap: 16px;
	}
	.when {
		display: flex;
		align-items: baseline;
		gap: 10px;
		color: var(--mute);
		font-size: 13px;
	}
	.when time {
		color: var(--ink);
		font-size: 14px;
	}
	.when b {
		margin-left: auto;
		font-weight: 500;
	}
	.text {
		font-size: 13px;
		line-height: 20px;
		overflow-wrap: anywhere;
		white-space: pre-wrap;
		user-select: text;
		-webkit-user-select: text;
	}
	.acts {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.copy {
		min-width: 70px;
	}
	dl {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: 4px 16px;
		padding-top: 12px;
		border-top: 1px solid var(--rule);
		font-size: 13px;
	}
	dt {
		max-width: 140px;
		color: var(--mute);
		overflow-wrap: anywhere;
	}
	dd {
		overflow-wrap: anywhere;
	}
	dd.m {
		font-size: 12px;
		line-height: 19px;
	}
	h3 {
		font-size: 13px;
		font-weight: 600;
	}
	ol {
		margin-top: -8px;
		font-size: 12px;
		line-height: 18px;
	}
	li {
		display: grid;
		grid-template-columns: 62px minmax(0, 1fr);
		gap: 8px;
		padding: 4px 8px;
		margin: 0 -8px;
		border-radius: 4px;
		color: var(--mute);
	}
	li span {
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		overflow: hidden;
		overflow-wrap: anywhere;
	}
	.me {
		background: var(--acc-w);
		color: var(--ink);
	}
	.failed {
		display: block;
	}
	@media (max-width: 760px) {
		.acts {
			display: grid;
			grid-template-columns: 1fr 1fr;
		}
		.acts :global(.btn) {
			padding: 0 6px;
		}
		dl {
			font-size: 14px;
		}
	}
</style>
