<!-- One measure of a machine on a dial, at the moment on screen. -->
<script lang="ts">
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { extent } from '#lib/derive/grid.ts';
	import { healthOf, measure, type MeasureName } from '#lib/derive/measures.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import type { Machine } from '#lib/wire/model.ts';
	import Dial from './Dial.svelte';

	let {
		machine,
		name,
		size = 'md'
	}: { machine: Machine; name: MeasureName; size?: 'sm' | 'md' | 'lg' } = $props();

	const m = $derived(measure(name));
	const full = $derived(m.full?.(machine) ?? 1);
	const read = (v: ReturnType<typeof seen.vitals>) => v && m.read(v);
	const turn = (v: number | null) => (v === null ? null : v / full);

	const value = $derived(read(seen.vitals(machine.name)));
	const now = $derived(read(fleet.vitals(machine.name)));
	const limit = $derived(m.limits?.(machine)[0] ?? null);
	const range = $derived.by(() => {
		const trend = history.machine(machine.name);
		if (!trend || !history.trends) return null;
		const { from, to } = time.window;
		const found = extent(history.trends, trend[name], from, to);
		return found && ([found[0] / full, found[1] / full] as const);
	});
</script>

<Dial
	label={m.label}
	turn={turn(value)}
	text={m.write(value)}
	health={healthOf(name, value, machine)}
	limit={turn(limit)}
	{range}
	now={turn(now)}
	past={time.past !== null}
	{size}
/>
