<!-- What heads a screen about one thing: how it is, what it is called, and a word on it. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Health } from '#lib/derive/status.ts';
	import Glyph from './Glyph.svelte';

	let { health, title, children }: { health: Health; title: string; children: Snippet } = $props();
</script>

<header>
	<Glyph is={health} size={16} />
	<h1>{title}</h1>
	<p class:is-bad={health === 'bad'}>{@render children()}</p>
</header>

<style>
	header {
		display: grid;
		grid-template-columns: auto auto minmax(0, 1fr);
		column-gap: 12px;
		align-items: center;
		padding: 20px 0 16px;
	}
	h1 {
		overflow-wrap: anywhere;
	}
	p {
		padding-top: 4px;
		color: var(--mute);
	}
	@media (max-width: 760px) {
		header {
			grid-template-columns: auto minmax(0, 1fr);
			padding: 4px 0 16px;
		}
		/* beside the first line of a title that takes two */
		header > :global(svg) {
			align-self: start;
			margin-top: 8px;
		}
		p {
			grid-column: 1 / 3;
		}
	}
</style>
