<!-- The machines that are off and may be: a line each. -->
<script lang="ts">
	import { seen } from '#lib/data/seen.svelte.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import type { Machine } from '#lib/wire/model.ts';

	let { machines }: { machines: readonly Machine[] } = $props();
</script>

<div class="rests">
	{#each machines as m (m.name)}
		{@const it = seen.machine(m)}
		<a href="/machines/{encodeURIComponent(m.name)}" data-machine={m.name} data-kind={it.kind}>
			<Glyph is={it.health} /><b>{m.name}</b><span>{it.say}</span>
		</a>
	{/each}
</div>

<style>
	.rests {
		display: flex;
		flex-wrap: wrap;
	}
	a {
		display: flex;
		align-items: center;
		gap: 8px;
		flex: 1;
		height: 40px;
		padding: 0 16px;
		border: 1px solid var(--rule);
		border-width: 1px 0 0 1px;
		font-size: 13px;
		white-space: nowrap;
	}
	b {
		font-weight: 500;
	}
	span {
		color: var(--mute);
	}
	@media (hover: hover) and (pointer: fine) {
		a:hover {
			background: var(--press);
		}
	}
	@media (max-width: 760px) {
		.rests {
			display: block;
		}
		a {
			height: 48px;
			border-left: 0;
			font-size: 15px;
		}
		span {
			margin-left: auto;
			font-size: 13px;
		}
		a:active {
			background: var(--press);
		}
	}
</style>
