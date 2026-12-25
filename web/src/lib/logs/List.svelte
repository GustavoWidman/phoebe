<!--
	The log: its rows, of which only the ones near the screen are drawn. New lines come in at the
	top while the reader is there, and wait above it while they are further down or have a line open
	beside it.
-->
<script lang="ts">
	import { untrack } from 'svelte';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { count, dayName, hms, when } from '#lib/derive/format.ts';
	import { router } from '#lib/router.svelte.ts';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import type { Ms } from '#lib/wire/model.ts';
	import type { Feed } from './feed.svelte.ts';
	import Line, { ROW } from './Line.svelte';
	import { fold, records, type Record } from './records.ts';
	import { rows as rowsOf } from './rows.ts';
	import { offsets, slice } from './window.ts';

	let {
		feed,
		folded,
		paused = false,
		moment = null,
		marks = null,
		opened = null,
		machine = true,
		unit = true,
		open
	}: {
		feed: Feed;
		folded: boolean;
		/** the reader does not follow the log: lines that arrive are not even mentioned */
		paused?: boolean;
		/** the moment in the past the lines are around */
		moment?: Ms | null;
		marks?: RegExp | null;
		opened?: string | null;
		machine?: boolean;
		unit?: boolean;
		open: (record: Record) => void;
	} = $props();

	/** rows drawn beyond the screen, on each side */
	const OVER = 24;
	/** the older lines are asked for this far before the end */
	const AHEAD = 1600;
	/** the advance of a 12px Geist Mono character */
	const CHARACTER = 7.2;

	let box: HTMLElement;
	let width = $state(0);
	let top = $state(0);
	let height = $state(0);

	const all = $derived.by(() => {
		const list = records(feed.lines);
		return folded ? fold(list) : list;
	});
	const rows = $derived(
		rowsOf(all, {
			moment,
			across: viewport.phone && width ? Math.floor((width - 32) / CHARACTER) : Infinity
		})
	);
	const at = $derived(
		offsets(
			rows.map((r) =>
				r.kind !== 'record' ? ROW.day : !viewport.phone ? ROW.desk : r.tall ? ROW.tall : ROW.short
			)
		)
	);
	const drawn = $derived(slice(at, top, height, OVER));

	/** where the list is scrolled to; on the phone the page scrolls, and the list with it */
	const measure = () => {
		const r = box.getBoundingClientRect();
		const phone = viewport.phone;
		top = phone ? Math.max(0, head() - r.top) : box.scrollTop;
		height = phone ? innerHeight : box.clientHeight;
		width = r.width;
	};
	/** what stands over the top of the page on the phone, and covers the list as it scrolls */
	const head = () => parseFloat(getComputedStyle(box).scrollMarginTop) || 0;
	const go = (to: number) => {
		if (viewport.phone) scrollTo(0, Math.max(0, to + box.offsetTop - head()));
		else box.scrollTop = to;
	};

	$effect(() => {
		void viewport.phone;
		measure();
		const seen = new ResizeObserver(measure);
		seen.observe(box);
		addEventListener('scroll', measure, { capture: true, passive: true });
		addEventListener('resize', measure);
		return () => {
			seen.disconnect();
			removeEventListener('scroll', measure, { capture: true });
			removeEventListener('resize', measure);
		};
	});

	/** the newest line is on screen: the reader watches the log rather than reads it */
	const watching = $derived(top < 8 && !paused && (viewport.phone || opened === null));
	$effect(() => feed.reading(!watching));

	$effect(() => {
		if (at[at.length - 1] - top - height < AHEAD) feed.older();
	});

	// the page keeps its place in the browser's history, and here the list scrolls in its stead
	$effect(() => (viewport.phone ? undefined : router.scrolls(() => box)));
	/** the entry of the history whose place the list has taken up */
	let entry: number | null = null;
	/** where the list was left, until it is long enough to be there again */
	let left = $state<number | null>(null);
	/** another search takes this one's place, and nobody left it anywhere yet */
	export function restart() {
		entry = router.nav.depth;
	}

	// the lines of another search start from their top; those around a moment, from the moment;
	// those the reader comes back to, from where they were left. that is for new answers alone:
	// what comes after them, and scrolling, leave the list be
	$effect(() => {
		if (!feed.answers) return;
		untrack(() => {
			const { depth, top: was } = router.nav;
			const opening = entry === null;
			left = !viewport.phone && depth !== entry && was ? was : null;
			entry = depth;
			if (left !== null) return;
			if (viewport.phone) {
				// where the page starts out is the frame's to say
				if (!opening && top > 0) go(0);
			} else {
				const index = moment === null ? -1 : rows.findIndex((r) => r.kind === 'moment');
				go(index > 0 ? at[index] - box.clientHeight * 0.35 : 0);
			}
		});
	});
	// further down than the first page goes, the end of the list is as near as it gets, which asks
	// for more; a reader who scrolls meanwhile is where they want to be
	let reached: number | null = null;
	$effect(() => {
		void at;
		if (left === null) reached = null;
		else if (reached !== null && box.scrollTop !== reached) left = null;
		else {
			go(left);
			reached = box.scrollTop;
			if (reached >= left - 1 || feed.status === 'end') left = null;
		}
	});

	export function release() {
		feed.release();
		go(0);
	}

	async function later() {
		await feed.newer();
		// the lines next to the moment stay in sight, the ones after them above
		requestAnimationFrame(() => {
			const index = rows.findIndex((r) => r.kind === 'moment');
			if (index > 0) go(at[index] - (viewport.phone ? innerHeight : box.clientHeight) * 0.5);
		});
	}

	/** the record `by` places from the opened one, brought on screen */
	export function step(by: number): Record | null {
		const index = all.findIndex((r) => r.id === opened);
		const next = all[index < 0 ? 0 : Math.max(0, Math.min(all.length - 1, index + by))];
		if (!next) return null;
		const row = rows.findIndex((r) => r.id === next.id);
		if (at[row] < top) go(at[row]);
		else if (at[row + 1] > top + height) go(at[row + 1] - height);
		return next;
	}

	const end = $derived.by(() => {
		switch (feed.status) {
			case 'failed':
				return all.length ? feed.why : '';
			case 'end':
				return all.length ? 'No older lines' : '';
			default:
				return feed.searchedTo !== null && !feed.lines.length
					? `Searched back to ${when(feed.searchedTo, clock.minute)}…`
					: '';
		}
	});
</script>

<div class="list" bind:this={box} role="log" aria-label="Log lines" aria-live="off">
	{#if feed.held.length && !paused}
		<button class="held" type="button" onclick={release}>
			{count(feed.held.length, 'new line')}
		</button>
	{/if}
	{#if moment !== null && feed.after !== 'none'}
		<button class="later" type="button" disabled={feed.after === 'asking'} onclick={later}>
			Show what came after
		</button>
	{/if}
	<div style:height="{drawn.before}px"></div>
	<div>
		{#each rows.slice(drawn.first, drawn.end) as row (row.id)}
			{#if row.kind === 'record'}
				<Line
					record={row.record}
					tall={row.tall}
					opened={row.id === opened}
					{marks}
					{machine}
					{unit}
					{open}
				/>
			{:else if row.kind === 'day'}
				<h3>{dayName(row.at, clock.minute)}</h3>
			{:else}
				<div class="moment"><time class="m">{hms(row.at)}</time></div>
			{/if}
		{/each}
	</div>
	<div style:height="{drawn.after}px"></div>
	<p class="end">{end}</p>
</div>

<style>
	.list {
		position: relative;
		height: 100%;
		margin: 0 -10px;
		overflow: hidden auto;
		overscroll-behavior: contain;
		overflow-anchor: none;
		scrollbar-width: thin;
		scrollbar-color: var(--faint) transparent;
	}
	h3,
	.moment {
		display: flex;
		align-items: center;
		height: 34px;
		padding: 0 10px;
		color: var(--mute);
		font-size: 12px;
		font-weight: 500;
	}
	.moment::after {
		content: '';
		flex: 1;
		border-top: 1px solid var(--acc);
	}
	.moment time {
		padding: 0 6px;
		margin-left: -6px;
		border-radius: 4px;
		background: var(--acc);
		color: var(--acc-ink);
		line-height: 20px;
	}
	.end {
		height: 40px;
		padding: 10px;
		color: var(--mute);
		font-size: 13px;
		line-height: 20px;
	}
	.held {
		position: sticky;
		top: 8px;
		z-index: 2;
		display: block;
		width: max-content;
		height: 32px;
		margin: 0 auto -32px;
		padding: 0 12px;
		border-radius: 999px;
		background: var(--ink);
		color: var(--bg);
		font-size: 13px;
		font-weight: 500;
		font-variant-numeric: tabular-nums;
		animation: drop 0.24s var(--e);
	}
	.later {
		height: 34px;
		padding: 0 10px;
		color: var(--acc);
		font-size: 13px;
	}
	@keyframes drop {
		from {
			opacity: 0;
			transform: translateY(-8px);
		}
	}
	@media (max-width: 760px) {
		.list {
			height: auto;
			margin: 0 calc(-1 * var(--pad));
			overflow: visible;
			scroll-margin-top: var(--over);
		}
		h3,
		.moment,
		.end,
		.later {
			padding-left: 16px;
			padding-right: 16px;
		}
		.held {
			position: fixed;
			top: calc(var(--over) + 8px);
			left: 50%;
			height: 40px;
			margin: 0;
			padding: 0 20px;
			font-size: 14px;
			transform: translateX(-50%);
		}
		@keyframes drop {
			from {
				opacity: 0;
				transform: translate(-50%, -8px);
			}
		}
	}
</style>
