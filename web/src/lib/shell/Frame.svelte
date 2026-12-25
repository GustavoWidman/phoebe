<!--
	What stays around every screen. On the desktop a column that fills the window, whose last part
	scrolls; on the phone the page itself scrolls, under its head and over the dock.
-->
<script lang="ts">
	import { tick, type Snippet } from 'svelte';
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

	// a new screen starts at its top; one gone back to, where it was left
	let path = router.nav.path;
	$effect.pre(() => {
		const { nav } = router;
		if (nav.path === path) return;
		path = nav.path;
		const top = nav.how === 'pop' ? nav.top : 0;
		tick().then(() => {
			if (viewport.phone) scrollTo(0, top);
			else if (main) main.scrollTop = top;
		});
	});
</script>

{#if viewport.phone}
	<Head />
	<main class:past={time.past !== null}>{@render children()}</main>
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
