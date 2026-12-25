<!-- A line's text, with what was searched for marked. -->
<script lang="ts">
	import { cut } from './filter.ts';

	let { text, marks = null }: { text: string; marks?: RegExp | null } = $props();
</script>

{#if marks}{#each cut(text, marks) as part, i (i)}{#if part.hit}<mark>
				{part.text}
			</mark>{:else}{part.text}{/if}{/each}{:else}{text}{/if}

<style>
	mark {
		border-radius: 2px;
		background: var(--acc-w);
		color: var(--acc);
	}
</style>
