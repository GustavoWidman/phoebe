<!-- A record on the list: when, how grave, who wrote it, what it says and how often. -->
<script lang="ts" module>
	/** the heights the list lays its rows out by */
	export const ROW = { desk: 25, short: 40, tall: 56, day: 34 };
</script>

<script lang="ts">
	import { hms } from '#lib/derive/format.ts';
	import type { Record } from './records.ts';
	import Text from './Text.svelte';
	import { unitName } from './names.ts';

	let {
		record,
		open,
		opened = false,
		marks = null,
		tall = false,
		machine = true,
		unit = true
	}: {
		record: Record;
		open: (record: Record) => void;
		opened?: boolean;
		marks?: RegExp | null;
		tall?: boolean;
		/** whether to say which machine, and which unit, where the list is of one alone */
		machine?: boolean;
		unit?: boolean;
	} = $props();

	const line = $derived(record.line);
	const grave = $derived(line.level === 'error' || line.level === 'warn');
	/** tabs and breaks take one place, so the text is as long as it looks */
	const text = $derived(line.text.slice(0, 600).replace(/\s+/g, ' '));
</script>

<button
	type="button"
	class="line m"
	class:tall
	class:opened
	data-level={line.level}
	data-id={record.id}
	aria-current={opened ? 'true' : undefined}
	onclick={() => open(record)}
>
	<time>{hms(line.at)}</time>
	<span class="level">{grave ? line.level : ''}</span>
	{#if machine}<span class="machine">{line.machine}</span>{/if}
	{#if unit}<span class="unit">{unitName(line.unit)}</span>{/if}
	<span class="text"><Text {text} {marks} /></span>
	<span class="more">
		{#if record.more.length}+{record.more.length}{/if}{#if record.folded.length}×{record.folded
				.length + 1}{/if}
	</span>
</button>

<style>
	.line {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		height: 25px;
		padding: 0 10px;
		border-radius: 4px;
		font-size: 12px;
		line-height: 25px;
		cursor: default;
		user-select: text;
		-webkit-user-select: text;
	}
	.line > * {
		flex: none;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--mute);
	}
	time {
		width: 60px;
	}
	.level {
		width: 36px;
	}
	.machine {
		width: 74px;
	}
	.unit {
		width: 148px;
	}
	.line .text {
		flex: 1;
		color: var(--ink2);
	}
	.more {
		min-width: 28px;
		text-align: right;
	}
	[data-level='error'] .level {
		color: var(--bad);
	}
	[data-level='error'] .text {
		color: var(--ink);
	}
	[data-level='warn'] .level {
		color: var(--warn-ink);
	}
	[data-level='debug'] .text {
		color: var(--mute);
	}
	.opened {
		background: var(--acc-w);
	}
	:focus-visible {
		outline-offset: -2px;
	}
	@media (hover: hover) and (pointer: fine) {
		.line:not(.opened):hover {
			background: var(--press);
		}
	}
	@media (max-width: 1240px) {
		.unit {
			width: 112px;
		}
		.machine {
			width: 64px;
		}
	}
	@media (max-width: 760px) {
		.line {
			display: grid;
			grid-template-columns: auto auto auto 1fr auto;
			grid-template-rows: 16px 16px;
			gap: 0 8px;
			height: 40px;
			padding: 4px 16px;
			border-radius: 0;
			line-height: 16px;
			user-select: none;
			-webkit-user-select: none;
		}
		.tall {
			grid-template-rows: 16px 32px;
			height: 56px;
		}
		.line > * {
			width: auto;
			font-size: 11px;
			line-height: 16px;
		}
		/* who wrote it comes before how grave it is, which most lines leave empty */
		.unit {
			order: 1;
			max-width: 44vw;
			color: var(--ink2);
		}
		.machine {
			order: 2;
		}
		.level {
			order: 3;
		}
		.more {
			order: 4;
			grid-column: 5;
			grid-row: 1;
			min-width: 0;
		}
		.line .text {
			order: 5;
			grid-column: 1 / -1;
			grid-row: 2;
			display: -webkit-box;
			align-self: start;
			-webkit-box-orient: vertical;
			-webkit-line-clamp: 1;
			line-clamp: 1;
			font-size: 12px;
			white-space: normal;
			word-break: break-all;
		}
		.tall .text {
			-webkit-line-clamp: 2;
			line-clamp: 2;
		}
		.line:active {
			background: var(--press);
		}
	}
</style>
