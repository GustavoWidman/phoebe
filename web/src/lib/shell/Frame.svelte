<!--
	What stays around every screen. On the desktop a column that fills the window, whose last part
	scrolls; on the phone the page itself scrolls, under its head and over the dock.
-->
<script lang="ts">
	import { onDestroy, tick, type Snippet } from 'svelte';
	import { router } from '#lib/router.svelte.ts';
	import { time } from '#lib/time/time.svelte.ts';
	import Sheet from '#lib/ui/Sheet.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import Band from './Band.svelte';
	import Dock from './Dock.svelte';
	import Finder from './Finder.svelte';
	import Head from './Head.svelte';
	import { keys } from './keys.svelte.ts';
	import Top from './Top.svelte';

	let { children }: { children: Snippet } = $props();

	let main = $state<HTMLElement>();
	let finding = $state(false);
	let sheet = $state<Sheet>();
	const find = () => (finding ? sheet?.leave() : (finding = true));

	router.scrolls(() => (viewport.phone ? document.scrollingElement! : main!));
	$effect(() => keys(find));

	/** how long a page may take to be as long as it was */
	const FILLS = 3000;
	let stop = () => {};
	/** scrolls to `top`, again as the page fills up, until it is there or the reader takes over */
	function restore(top: number) {
		stop();
		const page = viewport.phone ? document.scrollingElement! : main!;
		page.scrollTop = top;
		if (page.scrollTop >= top - 1) return;
		const fills = new ResizeObserver(() => {
			page.scrollTop = top;
			if (page.scrollTop >= top - 1) stop();
		});
		for (const part of [main!, ...main!.children]) fills.observe(part);
		const grows = new MutationObserver(() => {
			for (const part of main!.children) fills.observe(part);
		});
		grows.observe(main!, { childList: true });
		const late = setTimeout(() => stop(), FILLS);
		const TAKES = ['wheel', 'touchstart', 'pointerdown', 'keydown'];
		stop = () => {
			fills.disconnect();
			grows.disconnect();
			clearTimeout(late);
			for (const e of TAKES) removeEventListener(e, stop);
			stop = () => {};
		};
		for (const e of TAKES) addEventListener(e, stop, { passive: true });
	}

	// a new screen starts at its top; one gone back to or loaded again, where it was left
	let path = '';
	$effect.pre(() => {
		const { nav } = router;
		if (nav.path === path) return;
		path = nav.path;
		const top = nav.how === 'open' ? 0 : nav.top;
		tick().then(() => restore(top));
	});
	onDestroy(() => stop());
</script>

{#if viewport.phone}
	<Head />
	<main bind:this={main} class:past={time.past !== null}>{@render children()}</main>
	<Dock {find} />
{:else}
	<div class="desk">
		<Top {find} />
		<Band />
		<main bind:this={main} tabindex="-1">{@render children()}</main>
	</div>
{/if}

{#if finding}
	<Sheet bind:this={sheet} label="Go to" title="Go to" tall close={() => (finding = false)}>
		{#snippet children(leave)}<Finder {leave} />{/snippet}
	</Sheet>
{/if}

<style>
	.desk {
		display: flex;
		flex-direction: column;
		height: 100dvh;
		padding-top: env(safe-area-inset-top);
		overflow: hidden;
	}
	.desk main {
		flex: 1;
		min-height: 0;
		outline: 0;
		overflow: hidden auto;
		overscroll-behavior: contain;
		scrollbar-gutter: stable;
		scrollbar-width: thin;
		scrollbar-color: var(--faint) transparent;
	}
</style>
