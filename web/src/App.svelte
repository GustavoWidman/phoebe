<script lang="ts">
	import { onMount, type Component } from 'svelte';
	import { account } from '#lib/auth/account.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { servicePath } from '#lib/data/http.ts';
	import { router, type Route } from '#lib/router.svelte.ts';
	import Fleet from '#lib/screens/Fleet.svelte';
	import Missing from '#lib/screens/Missing.svelte';
	import Frame from '#lib/shell/Frame.svelte';
	import { take, told } from '#lib/time/address.ts';
	import { time } from '#lib/time/time.svelte.ts';

	/**
	 * A cold start loads the frame and the fleet; each other screen is its own chunk, loaded as
	 * soon as the first is up, so that opening one waits for nothing.
	 */
	const SCREENS = {
		machine: () => import('#lib/screens/Machine.svelte'),
		service: () => import('#lib/screens/Service.svelte'),
		alerts: () => import('#lib/screens/Alerts.svelte'),
		alert: () => import('#lib/screens/Alert.svelte'),
		logs: () => import('#lib/screens/Logs.svelte'),
		device: () => import('#lib/screens/Device.svelte')
	} satisfies Record<
		Exclude<Route['screen'], 'signin' | 'fleet'>,
		() => Promise<{ default: Component<never> }>
	>;
	type Name = keyof typeof SCREENS;
	type Screens = { [K in Name]?: Awaited<ReturnType<(typeof SCREENS)[K]>>['default'] };

	let screens = $state.raw<Screens>({});
	const load = (name: Name) =>
		screens[name] ?? SCREENS[name]().then((m) => (screens = { ...screens, [name]: m.default }));

	const route = $derived(router.route);
	$effect(() => {
		const { screen } = route;
		if (screen !== 'signin' && screen !== 'fleet') load(screen);
	});

	take(router.query);
	history.follow();
	$effect(() => {
		const words = told();
		void router.nav;
		if (!time.held && route.screen !== 'signin') router.set(words);
	});
	onMount(() => {
		const stop = fleet.connect();
		const soon = setTimeout(() => (Object.keys(SCREENS) as Name[]).forEach(load), 600);
		return () => (stop(), clearTimeout(soon));
	});

	/** a device that knows no fleet and has no session is likely on its way to sign in */
	const opened = $derived(fleet.known || account.live || fleet.freshness === 'lost');
	const name = $derived.by(() => {
		switch (route.screen) {
			case 'machine':
			case 'service':
				return route.name;
			case 'alert':
			case 'alerts':
				return 'Alerts';
			case 'logs':
				return 'Logs';
			case 'device':
				return 'This device';
			default:
				return null;
		}
	});
	const title = $derived(
		(fleet.firing.length ? `(${fleet.firing.length}) ` : '') + (name ? `${name}, phoebe` : 'phoebe')
	);
</script>

<svelte:head><title>{title}</title></svelte:head>

{#if route.screen === 'signin'}
	{#await import('#lib/auth/SignIn.svelte') then m}<m.default />{/await}
{:else if opened}
	<Frame>
		{#if !fleet.known}
			<!-- nothing to show yet, and nothing to say until it takes long enough to wonder -->
			{#if fleet.freshness === 'lost'}
				<div class="page waiting"><h1>No node answers</h1></div>
			{/if}
		{:else if route.screen === 'fleet'}
			<Fleet />
		{:else if route.screen === 'machine' && screens.machine}
			{@const machine = fleet.machineBy.get(route.name)}
			{#key route.name}
				{#if machine}<screens.machine {machine} />{:else}<Missing
						what="machine"
						name={route.name}
					/>{/if}
			{/key}
		{:else if route.screen === 'service' && screens.service}
			{@const service = fleet.serviceBy.get(servicePath(route))}
			{#key servicePath(route)}
				{#if service}<screens.service {service} />{:else}<Missing
						what="service"
						name="{route.name} on {route.machine}"
					/>{/if}
			{/key}
		{:else if route.screen === 'alerts' && screens.alerts}
			<screens.alerts />
		{:else if route.screen === 'alert' && screens.alert}
			{#key route.id}<screens.alert id={route.id} />{/key}
		{:else if route.screen === 'logs' && screens.logs}
			<screens.logs />
		{:else if route.screen === 'device' && screens.device}
			<screens.device />
		{/if}
	</Frame>
{/if}

<style>
	.waiting {
		padding-top: 72px;
	}
</style>
