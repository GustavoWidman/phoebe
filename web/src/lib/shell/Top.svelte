<!-- The top of the desktop: the screens, the machines, and the way to anything else. -->
<script lang="ts">
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { byPresence } from '#lib/derive/status.ts';
	import { router } from '#lib/router.svelte.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Icon from '#lib/ui/Icon.svelte';
	import Moon from '#lib/ui/Moon.svelte';
	import { TABS } from './nav.ts';

	let { find }: { find: () => void } = $props();

	const route = $derived(router.route);
	const machine = $derived(
		route.screen === 'machine' ? route.name : route.screen === 'service' ? route.machine : null
	);
	const apple = /Mac|iPhone|iPad/.test(navigator.userAgent);
</script>

<header>
	<a class="mark" href="/" aria-label="phoebe"><Moon size={19} /><span>phoebe</span></a>
	<nav aria-label="Main">
		{#each TABS as tab (tab.href)}
			<a
				href={tab.href}
				aria-current={tab.has.includes(route.screen) && !machine ? 'page' : undefined}
			>
				{tab.say}{#if tab.href === '/alerts' && fleet.firing.length}<b class="m">
						{fleet.firing.length}
					</b>{/if}
			</a>
		{/each}
	</nav>
	<nav class="machines" aria-label="Machines">
		{#each byPresence(fleet.machines) as m (m.name)}
			<a
				href="/machines/{encodeURIComponent(m.name)}"
				aria-current={m.name === machine ? 'page' : undefined}
			>
				<Glyph is={seen.machine(m).health} size={9} />{m.name}
			</a>
		{/each}
	</nav>
	<button class="find" type="button" onclick={find}>
		<Icon name="search" size={16} /><span>Go to…</span><kbd>{apple ? '⌘K' : 'Ctrl K'}</kbd>
	</button>
	<a
		class="icon"
		href="/device"
		aria-label="This device"
		title="This device"
		aria-current={route.screen === 'device' ? 'page' : undefined}
	>
		<Icon name="device" size={18} />
	</a>
</header>

<style>
	header {
		display: flex;
		align-items: center;
		gap: 20px;
		height: 48px;
		padding: 0 var(--pad);
		flex: none;
	}
	.mark {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 15px;
		font-weight: 600;
		letter-spacing: -0.01em;
	}
	nav {
		display: flex;
		gap: 2px;
	}
	nav a {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 30px;
		padding: 0 10px;
		border-radius: 8px;
		color: var(--mute);
		font-size: 13px;
		white-space: nowrap;
	}
	[aria-current] {
		color: var(--ink);
		background: var(--bg2);
	}
	nav b {
		min-width: 16px;
		padding: 0 4px;
		border-radius: 4px;
		background: var(--bad);
		color: var(--bg);
		font-size: 11px;
		font-weight: 600;
		line-height: 16px;
		text-align: center;
	}
	/* it scrolls where there is no room for all, and fades out to say so */
	.machines {
		min-width: 0;
		padding: 0 24px 0 20px;
		border-left: 1px solid var(--rule);
		overflow: auto hidden;
		scrollbar-width: none;
		mask-image: linear-gradient(to left, transparent, var(--ink) 24px);
	}
	.find {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 190px;
		height: 30px;
		margin-left: auto;
		padding: 0 10px;
		border: 1px solid var(--rule);
		border-radius: 8px;
		color: var(--mute);
		font-size: 13px;
		flex: none;
	}
	kbd {
		margin-left: auto;
		font: 400 11px/16px var(--m);
	}
	.icon {
		margin-left: -8px;
		flex: none;
	}
	@media (hover: hover) and (pointer: fine) {
		nav a:hover,
		.find:hover {
			color: var(--ink);
		}
	}
	@media (max-width: 1240px) {
		header {
			gap: 12px;
		}
		.machines {
			padding-left: 12px;
		}
		.find {
			width: auto;
		}
		.find span {
			display: none;
		}
	}
	@media (max-width: 1000px) {
		.mark span {
			display: none;
		}
	}
</style>
