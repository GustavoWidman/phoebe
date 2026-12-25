<!--
	One row of the shared axis: what it is on the left, how it went on the axis, and, where there
	is a column for it, a word on the right. On the phone the two stand over each other.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		name,
		children,
		after,
		short = false
	}: { name: Snippet; children: Snippet; after?: Snippet; short?: boolean } = $props();
</script>

<div class="track" class:short class:wide={!!after}>
	<div class="name">{@render name()}</div>
	<div class="lane">{@render children()}</div>
	{#if after}<div class="after">{@render after()}</div>{/if}
</div>

<style>
	.track {
		display: grid;
		grid-template-columns: var(--gutter) minmax(0, 1fr);
		column-gap: var(--gap);
		height: 60px;
		border-top: 1px solid var(--rule);
	}
	.wide {
		grid-template-columns: var(--gutter) minmax(0, 1fr) var(--aside);
	}
	.short {
		height: 40px;
	}
	.name {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
		font-size: 13px;
	}
	.lane {
		position: relative;
		min-width: 0;
	}
	.after {
		align-self: center;
		color: var(--mute);
		font-size: 13px;
	}
	@media (max-width: 760px) {
		.track {
			display: block;
			height: 104px;
		}
		.short {
			height: 74px;
		}
		.name {
			height: 32px;
			padding-top: 4px;
			font-size: 15px;
		}
		.lane {
			height: 66px;
		}
		.short .lane {
			height: 36px;
		}
		.after {
			display: none;
		}
	}
</style>
