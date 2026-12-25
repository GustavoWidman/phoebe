<!-- A thing that is on or off, and takes effect at once. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		on,
		set,
		disabled = false,
		children
	}: {
		on: boolean;
		set: (on: boolean) => void;
		disabled?: boolean;
		children: Snippet;
	} = $props();
</script>

<button type="button" role="switch" aria-checked={on} {disabled} onclick={() => set(!on)}>
	<i></i>{@render children()}
</button>

<style>
	button {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		height: 30px;
		font-size: 13px;
		color: var(--mute);
		white-space: nowrap;
	}
	i {
		position: relative;
		width: 26px;
		height: 16px;
		border-radius: 999px;
		background: var(--faint);
		transition: background-color 0.16s;
	}
	i::after {
		content: '';
		position: absolute;
		left: 2px;
		top: 2px;
		width: 12px;
		height: 12px;
		border-radius: 999px;
		background: var(--bg);
		transition: transform 0.2s var(--e);
	}
	[aria-checked='true'] {
		color: var(--ink);
	}
	[aria-checked='true'] i {
		background: var(--ink);
	}
	[aria-checked='true'] i::after {
		transform: translateX(10px);
	}
	@media (max-width: 760px) {
		button {
			height: 44px;
			font-size: 14px;
		}
	}
</style>
