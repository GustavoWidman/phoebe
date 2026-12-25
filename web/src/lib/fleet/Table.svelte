<!-- Every machine and every measure, as numbers. -->
<script lang="ts">
	import { seen } from '#lib/data/seen.svelte.ts';
	import { say } from '#lib/derive/format.ts';
	import { MEASURES, healthOf, measure, type MeasureName } from '#lib/derive/measures.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import type { Machine } from '#lib/wire/model.ts';

	let { machines }: { machines: readonly Machine[] } = $props();
	const names = Object.keys(MEASURES) as MeasureName[];
	/** what fits a phone, and what a narrow window can do without */
	const FEW: MeasureName[] = ['cpu', 'mem', 'disk', 'load'];
	const MOST: MeasureName[] = [...FEW, 'temp', 'rx', 'tx'];
	const room = (n: MeasureName) => (FEW.includes(n) ? 'few' : MOST.includes(n) ? 'most' : 'all');
</script>

<table>
	<thead>
		<tr>
			<th scope="col">Machine</th>
			<th scope="col" class="state">State</th>
			{#each names as n (n)}<th scope="col" data-room={room(n)}>{measure(n).label}</th>{/each}
		</tr>
	</thead>
	<tbody>
		{#each machines as m (m.name)}
			{@const it = seen.machine(m)}
			{@const vitals = seen.vitals(m.name)}
			<tr data-machine={m.name} data-kind={it.kind}>
				<th scope="row">
					<span>
						<Glyph is={it.health} /><a class="link" href="/machines/{encodeURIComponent(m.name)}">
							{m.name}
						</a>
					</span>
				</th>
				<td class="state">{it.say}</td>
				{#each names as n (n)}
					{@const value = vitals && measure(n).read(vitals)}
					{@const health = healthOf(n, value, m)}
					<td
						class="m"
						data-room={room(n)}
						class:is-warn={health === 'warn'}
						class:is-bad={health === 'bad'}
					>
						{say(measure(n).write(value))}
					</td>
				{/each}
			</tr>
		{/each}
	</tbody>
</table>

<style>
	table {
		width: 100%;
		border-collapse: collapse;
	}
	th,
	td {
		height: 40px;
		padding: 0 16px 0 0;
		border-top: 1px solid var(--rule);
		font-size: 13px;
		text-align: right;
		white-space: nowrap;
	}
	thead th {
		height: 34px;
		border: 0;
		color: var(--mute);
		font-weight: 500;
	}
	th:first-child {
		padding-left: 16px;
		text-align: left;
	}
	th span {
		display: flex;
		align-items: center;
		gap: 8px;
		font-weight: 600;
	}
	td {
		color: var(--ink2);
		font-size: 12px;
	}
	.is-warn {
		color: var(--warn-ink);
	}
	.is-bad {
		color: var(--bad);
	}
	.state {
		color: var(--mute);
		font-size: 13px;
		text-align: left;
	}
	@media (max-width: 1240px) {
		[data-room='all'] {
			display: none;
		}
	}
	@media (max-width: 760px) {
		.state,
		[data-room='most'] {
			display: none;
		}
		th,
		td {
			height: 48px;
			font-size: 14px;
		}
		th span {
			font-size: 15px;
		}
	}
</style>
