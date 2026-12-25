<!-- The mark: a crescent, in the accent. -->
<script lang="ts">
	let { size = 20 }: { size?: number } = $props();
</script>

<svg viewBox="0 0 20 20" width={size} height={size} aria-hidden="true">
	<path d="M10.9 1.2A8.6 8.6 0 1 0 18.8 12.9 7.4 7.4 0 0 1 10.9 1.2Z" />
</svg>

<style>
	path {
		fill: var(--acc);
	}
</style>
