<!-- How long the window is. -->
<script lang="ts">
	import Choice from '#lib/ui/Choice.svelte';
	import { LENGTHS, time, type Length } from './time.svelte.ts';

	const options = (Object.keys(LENGTHS) as Length[]).map((l) => [l, l] as const);
</script>

<Choice label="Time range" {options} value={time.length} choose={(l) => time.over(l)} />
