<!--
	The logs of the whole fleet at the moment on screen: which machines and units, how many over
	the window, and the lines themselves, live or around a moment in the past.
-->
<script lang="ts">
	import { Ask } from '#lib/data/ask.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { SOURCES } from '#lib/data/http.ts';
	import { number, sameDay, day, hms } from '#lib/derive/format.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import Around from '#lib/logs/Around.svelte';
	import Facets from '#lib/logs/Facets.svelte';
	import { Feed, same } from '#lib/logs/feed.svelte.ts';
	import {
		choose,
		marks as marksOf,
		narrowed,
		params,
		read,
		search as searchOf,
		volumeUrl,
		ALL,
		type Filter
	} from '#lib/logs/filter.ts';
	import Histogram from '#lib/logs/Histogram.svelte';
	import List from '#lib/logs/List.svelte';
	import { unitName } from '#lib/logs/names.ts';
	import type { Record } from '#lib/logs/records.ts';
	import { router } from '#lib/router.svelte.ts';
	import { search as focus } from '#lib/shell/keys.svelte.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import Choice from '#lib/ui/Choice.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import Sheet from '#lib/ui/Sheet.svelte';
	import Switch from '#lib/ui/Switch.svelte';
	import { pref } from '#lib/ui/prefs.svelte.ts';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import { parseLogSources, parseLogVolume } from '#lib/wire/parse.ts';

	const PAUSE = 280;
	const LEVELS = $derived([
		['all', 'All'],
		['warn', viewport.phone ? 'Warn' : 'Warnings'],
		['error', viewport.phone ? 'Error' : 'Errors']
	] as const);

	let last: Filter = read(router.query);
	/** the search of the address, the same object until it asks for something else */
	const filter = $derived.by(() => {
		const next = read(router.query);
		return same(next, last) ? last : (last = next);
	});
	/** on the way from now to a moment that does not hold still yet, whose lines are none of now's */
	const leaving = $derived(time.past !== null && history.at === null);
	const asked = $derived(
		leaving ? null : history.at === null ? filter : { ...filter, until: history.at }
	);
	const folds = pref('fold', ['yes', 'no'], 'yes');
	let paused = $state(false);

	/** on the phone the list starts at the moment, with what came after it a tap away */
	const feed = new Feed(() => asked, { later: viewport.phone ? 0 : 60 });
	const sources = new Ask(() => SOURCES, parseLogSources, { every: () => 300_000 });
	const volume = new Ask(() => volumeUrl(filter, history.span), parseLogVolume, {
		every: () => 30_000,
		like: () => true
	});

	const marks = $derived(marksOf(filter.q));
	const hidden = $derived([
		...filter.machine
			.filter((m) => m.startsWith('!'))
			.map((name) => ({ of: 'machine' as const, name })),
		...filter.unit.filter((u) => u.startsWith('!')).map((name) => ({ of: 'unit' as const, name }))
	]);
	const wanted = (names: string[]) => names.filter((n) => !n.startsWith('!'));

	let typed = $state(last.q);
	let input: HTMLInputElement;
	let list = $state<List>();
	let opened = $state.raw<Record | null>(null);
	let sheet = $state<'machine' | 'unit' | null>(null);

	function change(part: Partial<Filter>) {
		const { to: _, ...choices } = params({ ...filter, ...part });
		if (part.q !== undefined) typed = part.q;
		opened = null;
		list?.restart();
		router.set(choices);
	}
	// the address changed under the search: a link, or the way back
	$effect(() => {
		typed = filter.q;
	});
	$effect(() => {
		const q = typed;
		if (q.trim() === filter.q.trim()) return;
		const wait = setTimeout(() => change({ q }), PAUSE);
		return () => clearTimeout(wait);
	});
	$effect(() => {
		if (!focus.wanted) return;
		input.focus();
		input.select();
		focus.taken();
	});

	const total = $derived.by(() => {
		const v = volume.value;
		if (feed.slow) return 'Searching…';
		if (volume.failed) return '';
		if (!v || volume.behind) return v ? 'Counting…' : '';
		const sum = [v.other, v.warn, v.error].flat().reduce((a, b) => a + b, 0);
		return `${number(sum)} ${sum === 1 ? 'line' : 'lines'}`;
	});
	const none = $derived(!feed.lines.length && (feed.status === 'end' || feed.status === 'failed'));
	/** a search the server cannot read, which is the reader's to mend */
	const wrong = $derived(feed.refused && !!filter.q && !feed.lines.length);

	const follow = $derived(time.past === null && !paused);
	function setFollow(on: boolean) {
		if (on && time.past !== null) time.now();
		paused = !on;
		if (on) list?.release();
	}

	const said = (names: string[], one: string, many: string) =>
		!names.length ? one : names.length === 1 ? unitName(names[0]) : `${names.length} ${many}`;

	function key(e: KeyboardEvent) {
		if (e.metaKey || e.ctrlKey || e.altKey || document.querySelector('dialog[open]')) return;
		const typing = e.target === input;
		if (e.target instanceof HTMLInputElement && !typing) return;
		if (typing && (e.key === 'Enter' || e.key === 'ArrowDown')) {
			e.preventDefault();
			input.blur();
			if (!viewport.phone) opened = list?.step(0) ?? opened;
			return;
		}
		if (typing) return;
		const by = { j: 1, ArrowDown: 1, k: -1, ArrowUp: -1 }[e.key];
		if (by) {
			e.preventDefault();
			opened = list?.step(by) ?? opened;
		} else if (e.key === 'Escape' && opened) {
			e.preventDefault();
			opened = null;
		}
	}
	$effect(() => {
		// before the app's own keys, which give Escape another meaning
		addEventListener('keydown', key, { capture: true });
		return () => removeEventListener('keydown', key, { capture: true });
	});
</script>

{#snippet searchBox()}
	<label class="search" class:wrong>
		<Icon name="search" size={viewport.phone ? 18 : 16} />
		<input
			bind:this={input}
			bind:value={typed}
			type="search"
			placeholder="Search the log…"
			aria-label="Search the log"
			title={'word  "a phrase"  -without  /pattern/'}
			autocomplete="off"
			autocapitalize="none"
			spellcheck="false"
			enterkeyhint="search"
		/>
		{#if typed}
			<button type="button" aria-label="Clear the search" onclick={() => (typed = '')}>
				<Icon name="close" size={14} />
			</button>
		{:else if !viewport.phone}<kbd>/</kbd>{/if}
	</label>
{/snippet}
{#snippet levels()}
	<Choice
		label="Least severe level"
		options={LEVELS}
		value={filter.level === null ? 'all' : filter.level === 'error' ? 'error' : 'warn'}
		choose={(v) => change({ level: v === 'all' ? null : v })}
	/>
{/snippet}
{#snippet switches()}
	<Switch on={folds.value === 'yes'} set={(on) => (folds.value = on ? 'yes' : 'no')}>
		Fold repeats
	</Switch>
	<Switch on={follow} set={setFollow}>Follow</Switch>
{/snippet}
{#snippet chips()}
	{#each hidden as { of, name } (of + name)}
		{@const bare = name.slice(1)}
		<button
			class="chip"
			type="button"
			aria-label="Show {unitName(bare)} again"
			onclick={() => change({ [of]: choose(filter[of], bare, null) })}
		>
			{unitName(bare)} hidden<Icon name="close" size={12} />
		</button>
	{/each}
{/snippet}
{#snippet lines()}
	<List
		bind:this={list}
		{feed}
		folded={folds.value === 'yes'}
		{paused}
		moment={feed.answers?.until ?? null}
		{marks}
		opened={opened?.id ?? null}
		machine={wanted(filter.machine).length !== 1}
		unit={wanted(filter.unit).length !== 1}
		open={(r) => (opened = opened?.id === r.id ? null : r)}
	/>
	{#if none}
		<div class="none">
			<p>
				{#if feed.status === 'failed'}{feed.why}{:else if narrowed(filter)}No line matches{:else}Nothing
					was logged{/if}{#if feed.status === 'end' && history.at !== null}
					{' '}before {sameDay(history.at, clock.minute) ? '' : `${day(history.at)} `}{hms(
						history.at
					)}{/if}
			</p>
			{#if narrowed(filter)}
				<button class="btn" type="button" onclick={() => change(ALL)}>Clear the search</button>
			{/if}
		</div>
	{/if}
{/snippet}

{#if viewport.phone}
	<div class="page">
		<div class="find">{@render searchBox()}</div>
		<div class="picks">
			<button
				class="chip"
				class:on={filter.machine.length}
				type="button"
				onclick={() => (sheet = 'machine')}
			>
				<span class="ell">{said(wanted(filter.machine), 'Machine', 'machines')}</span>
				<Icon name="down" size={14} />
			</button>
			<button
				class="chip"
				class:on={filter.unit.length}
				type="button"
				onclick={() => (sheet = 'unit')}
			>
				<span class="ell">{said(wanted(filter.unit), 'Unit', 'units')}</span>
				<Icon name="down" size={14} />
			</button>
			{@render levels()}
		</div>
		<div class="histogram"><Histogram volume={volume.value} level={filter.level} /></div>
		<div class="switches">
			<span class="total">{total}</span>
			{@render switches()}
		</div>
		{#if hidden.length}<div class="chips">{@render chips()}</div>{/if}
		{@render lines()}
	</div>
	{#if sheet}
		{@const only = sheet}
		<Sheet
			label={only === 'machine' ? 'Machines' : 'Units'}
			title={only === 'machine' ? 'Machines' : 'Units'}
			tall={only === 'unit'}
			close={() => (sheet = null)}
		>
			{#snippet children()}<Facets {filter} sources={sources.value} {change} {only} />{/snippet}
		</Sheet>
	{/if}
	{#if opened}
		{@const record = opened}
		<Sheet label="Log line" title={unitName(record.line.unit)} tall close={() => (opened = null)}>
			{#snippet children()}
				<Around {record} {marks} change={(by) => change(by(filter))} />
			{/snippet}
		</Sheet>
	{/if}
{:else}
	<div class="desk">
		<div class="facets"><Facets {filter} sources={sources.value} {change} /></div>
		<div class="over">
			<div class="histogram"><Histogram volume={volume.value} level={filter.level} /></div>
			<div class="side">{@render levels()}<span class="total">{total}</span></div>
		</div>
		<div class="tools">
			{@render searchBox()}
			<div class="chips">{@render chips()}</div>
			{@render switches()}
		</div>
		<div class="lines">
			<div class="held">{@render lines()}</div>
			{#if opened}
				{@const record = opened}
				<aside aria-label="Log line">
					<header>
						<h2 class="ell">{unitName(record.line.unit)}</h2>
						<button class="icon" type="button" aria-label="Close" onclick={() => (opened = null)}>
							<Icon name="close" size={18} />
						</button>
					</header>
					<Around {record} {marks} change={(by) => change(by(filter))} />
				</aside>
			{/if}
		</div>
	</div>
{/if}

<style>
	.search {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 32px;
		padding: 0 10px;
		border: 1px solid var(--rule2);
		border-radius: 8px;
		color: var(--mute);
		cursor: text;
	}
	.search:focus-within {
		border-color: var(--acc);
	}
	.search.wrong {
		border-color: var(--warn);
	}
	input {
		color: var(--ink);
		font-size: 13px;
	}
	input:focus-visible {
		outline: 0;
	}
	kbd {
		font: 400 11px/16px var(--m);
	}
	.search button {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		margin-right: -6px;
	}
	.total {
		min-height: 20px;
		color: var(--mute);
		font-size: 13px;
		line-height: 20px;
		font-variant-numeric: tabular-nums;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 28px;
		padding: 0 8px 0 10px;
		border-radius: 8px;
		background: var(--bg2);
		color: var(--ink2);
		font-size: 12px;
		white-space: nowrap;
	}
	.none {
		position: absolute;
		inset: 0;
		display: grid;
		place-content: center;
		justify-items: center;
		gap: 12px;
		padding: 0 24px;
		background: var(--bg);
		color: var(--ink2);
		text-align: center;
	}

	.desk {
		display: grid;
		grid-template-columns: var(--gutter) minmax(0, 1fr);
		grid-template-rows: auto auto minmax(0, 1fr);
		column-gap: var(--gap);
		height: 100%;
		padding: 0 var(--pad);
	}
	.facets {
		grid-row: 1 / -1;
		margin: 0 -8px;
		padding: 16px 8px 24px;
		overflow: hidden auto;
		overscroll-behavior: contain;
		scrollbar-width: none;
	}
	.over {
		display: grid;
		grid-template-columns: minmax(0, 1fr) var(--aside);
		column-gap: var(--gap);
		align-items: center;
		margin-top: 12px;
	}
	.histogram {
		height: 60px;
	}
	.side {
		display: grid;
		justify-items: end;
		gap: 6px;
	}
	.tools {
		display: flex;
		align-items: center;
		gap: 20px;
		margin: 12px 0 8px;
	}
	.tools .search {
		flex: 0 1 420px;
	}
	.chips {
		display: flex;
		gap: 6px;
		flex: 1;
		min-width: 0;
		overflow: auto hidden;
		scrollbar-width: none;
	}
	.lines {
		display: flex;
		min-height: 0;
	}
	.held {
		position: relative;
		flex: 1;
		min-width: 0;
	}
	aside {
		width: min(480px, 46%);
		margin: 0 calc(-1 * var(--pad)) 0 24px;
		padding: 12px var(--pad) 28px 20px;
		border: 1px solid var(--rule);
		border-width: 1px 0 0 1px;
		border-radius: 12px 0 0 0;
		background: var(--panel);
		overflow: hidden auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
		scrollbar-color: var(--faint) transparent;
		animation: enter 0.2s var(--e);
	}
	aside header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 0 -8px 8px 0;
	}
	@keyframes enter {
		from {
			opacity: 0;
			transform: translateX(12px);
		}
	}

	@media (max-width: 760px) {
		.page {
			--over: calc(44px + var(--top) + 52px);
			position: relative;
			min-height: 100dvh;
		}
		/* stays with the reader down the log */
		.find {
			position: sticky;
			top: calc(44px + var(--top));
			z-index: 3;
			margin: 0 calc(-1 * var(--pad));
			padding: 0 var(--pad) 8px;
			background: var(--bg);
		}
		.search {
			height: 44px;
			padding: 0 12px;
			border: 1px solid transparent;
			border-radius: 12px;
			background: var(--bg2);
		}
		input {
			font-size: 16px;
		}
		.search button {
			width: 44px;
			height: 44px;
			margin-right: -12px;
		}
		.picks {
			display: flex;
			gap: 8px;
			justify-content: space-between;
		}
		.chip {
			height: 36px;
			padding: 0 10px 0 12px;
			border-radius: 12px;
			font-size: 14px;
		}
		.picks .chip {
			flex: 0 1 auto;
			min-width: 0;
		}
		.on {
			background: var(--ink);
			color: var(--bg);
		}
		/* what is chosen takes the room of the sign that one may choose */
		.on > :global(svg) {
			display: none;
		}
		.histogram {
			height: 44px;
			margin-top: 12px;
		}
		.switches {
			display: flex;
			align-items: center;
			gap: 16px;
			border-bottom: 1px solid var(--rule);
			margin: 0 calc(-1 * var(--pad));
			padding: 0 var(--pad);
		}
		.total {
			margin-right: auto;
		}
		.chips {
			padding: 8px 0;
		}
		.none {
			inset: 300px 0 auto;
		}
	}
	@media (max-width: 380px) {
		.picks .chip > :global(svg) {
			display: none;
		}
	}
	/* the levels and the count have a row of their own where they do not fit beside the rest */
	@media (max-width: 350px) {
		.picks,
		.switches {
			flex-wrap: wrap;
			justify-content: flex-start;
			row-gap: 0;
		}
		.picks > :global(.choice),
		.total {
			flex: 1 0 100%;
		}
		.picks > :global(.choice),
		.total {
			margin-top: 8px;
		}
		.picks > :global(.choice > button) {
			flex: 1;
		}
		.none {
			top: 320px;
		}
	}
</style>
