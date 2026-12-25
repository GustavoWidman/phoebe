<!-- The top of the phone: the way back, or the mark; the moment on screen; this device. -->
<script lang="ts">
	import { router } from '#lib/router.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import Moon from '#lib/ui/Moon.svelte';
	import Clock from './Clock.svelte';
	import { above } from './nav.ts';

	const up = $derived(above(router.route));

	const back = (e: MouseEvent) => {
		e.preventDefault();
		router.back(up!.href);
	};
</script>

<header>
	{#if up}
		<a class="up" href={up.href} onclick={back}>
			<Icon name="left" size={24} /><span class="ell">{up.say}</span>
		</a>
	{:else}
		<a class="mark" href="/" aria-label="phoebe"><Moon /></a>
	{/if}
	<Clock small />
	<a class="device" href="/device" aria-label="This device"><Icon name="device" /></a>
</header>

<style>
	header {
		position: sticky;
		top: 0;
		z-index: 4;
		display: flex;
		align-items: center;
		height: calc(44px + var(--top));
		padding: var(--top) 4px 0 0;
		background: var(--bg);
	}
	.mark,
	.device {
		display: grid;
		place-items: center;
		width: 52px;
		height: 44px;
	}
	.up {
		display: flex;
		align-items: center;
		gap: 2px;
		min-width: 0;
		height: 44px;
		padding: 0 16px 0 8px;
		color: var(--ink2);
	}
	header > :global(.small) {
		margin-left: auto;
	}
	.device {
		width: 44px;
		color: var(--ink2);
	}
</style>
