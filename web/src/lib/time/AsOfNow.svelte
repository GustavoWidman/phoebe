<!-- Said of what keeps no history, while the rest of the screen is in the past. -->
<script lang="ts">
	import { time } from './time.svelte.ts';
</script>

{#if time.past !== null}<small>as of now</small>{/if}

<style>
	small {
		margin-left: 6px;
		color: var(--acc);
		font-size: 12px;
		font-weight: 400;
	}
</style>
