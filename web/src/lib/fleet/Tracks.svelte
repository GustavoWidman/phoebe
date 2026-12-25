<!-- One measure of every machine, over each other on the shared axis. -->
<script lang="ts">
	import MachineLane from '#lib/charts/MachineLane.svelte';
	import Track from '#lib/charts/Track.svelte';
	import { history } from '#lib/data/history.svelte.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { say } from '#lib/derive/format.ts';
	import { extent } from '#lib/derive/grid.ts';
	import { measure, measuresOf, type LaneName } from '#lib/derive/measures.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import type { Machine } from '#lib/wire/model.ts';

	let { machines, lane }: { machines: readonly Machine[]; lane: LaneName } = $props();

	const first = $derived(measuresOf(lane)[0]);
	const between = (name: string) => {
		const trend = history.machine(name);
		const { from, to } = time.window;
		const found = trend && history.trends && extent(history.trends, trend[first], from, to);
		if (!found) return '';
		const [least, most] = found.map((v) => say(measure(first).write(v)));
		return least === most ? `Steady at ${most}` : `Between ${least} and ${most}`;
	};
</script>

<div>
	{#each machines as machine (machine.name)}
		{@const vitals = seen.vitals(machine.name)}
		<Track>
			{#snippet name()}
				<Glyph is={seen.machine(machine).health} />
				<a class="ell link" href="/machines/{encodeURIComponent(machine.name)}">{machine.name}</a>
				<b class="m">
					{measuresOf(lane)
						.map((n) => say(measure(n).write(vitals && measure(n).read(vitals))))
						.join('  ')}
				</b>
			{/snippet}
			<MachineLane {machine} name={lane} />
			{#snippet after()}{lane === 'net' ? '' : between(machine.name)}{/snippet}
		</Track>
	{/each}
</div>

<style>
	div {
		border-bottom: 1px solid var(--rule);
	}
	a {
		font-weight: 500;
	}
	b {
		margin-left: auto;
		font-weight: 400;
		white-space: pre;
	}
</style>
