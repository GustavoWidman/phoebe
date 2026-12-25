<!-- One thing measured on a machine, over the window. -->
<script lang="ts">
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { cores, measure, measuresOf, type LaneName } from '#lib/derive/measures.ts';
	import type { Machine } from '#lib/wire/model.ts';
	import Lane from './Lane.svelte';

	let { machine, name }: { machine: Machine; name: LaneName } = $props();

	const names = $derived(measuresOf(name));
	const trend = $derived(history.machine(machine.name));
	const vitals = $derived(fleet.vitals(machine.name));
	const away = $derived(history.away(machine));
	const lines = $derived(
		names.map((n, i) => ({
			values: trend?.[n] ?? [],
			now: vitals && measure(n).read(vitals),
			failing: i ? [] : away
		}))
	);
</script>

<Lane
	label="{names.map((n) => measure(n).label).join(', ')} of {machine.name}"
	metric={name}
	grid={history.trends}
	{lines}
	least={name === 'load' ? cores(machine) : 0}
	limit={name === 'load' && machine.hardware ? cores(machine) : null}
/>
