<!--
	Signing in: the app asks the nodes' tailnet addresses every few seconds and signs itself in
	through the first that answers, then says until when the session lasts. It sits outside the
	frame, before any fleet has loaded.
-->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import { date } from '#lib/derive/format.ts';
	import { router } from '#lib/router.svelte.ts';
	import Facts from '#lib/ui/Facts.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Moon from '#lib/ui/Moon.svelte';
	import { noun, standalone as isStandalone } from '#lib/ui/platform.ts';
	import { back } from './access.ts';
	import { device as stored } from './device.ts';
	import { PROBING, hosts, name, next, ping, signIn, step, type Phase } from './signin.ts';

	const D = 864e5;
	const device = noun();
	const standalone = isStandalone();
	const after = back();

	let phase = $state.raw<Phase>(PROBING);
	/** a session this device held, which the server no longer takes */
	let expired = $state(false);
	let list: string[] | null = null;
	let addr = $state<string | null>(null);
	let copied = $state(false);
	let checked = $state<number | null>(null);
	let timer: ReturnType<typeof setTimeout> | undefined;
	let clock: ReturnType<typeof setInterval> | undefined;
	let gone = false;

	stored.session().then((s) => (expired = !!s && (!!s.ended || s.viewer.expires_at <= Date.now())));

	async function round() {
		clearTimeout(timer);
		if (gone || document.hidden) return;
		try {
			list ??= await hosts();
			addr = list[0] ?? null;
			const via = await ping(list);
			if (!via) phase = step(phase, { kind: 'unanswered' }, Date.now());
			else {
				phase = step(phase, { kind: 'answered', via }, Date.now());
				phase = step(phase, await signIn(via), Date.now());
			}
		} catch {
			phase = step(phase, { kind: 'failed', why: 'no phoebe node answered' }, Date.now());
		}
		const at = next(phase, Date.now());
		if (at !== null && !gone) timer = setTimeout(round, Math.max(0, at - Date.now()));
	}

	const again = () => {
		phase = PROBING;
		round();
	};
	const shown = () => {
		if (!document.hidden && phase.kind === 'probing') round();
	};
	document.addEventListener('visibilitychange', shown);
	clock = setInterval(() => {
		checked =
			phase.kind === 'probing' && phase.checked !== null
				? Math.max(0, Math.floor((Date.now() - phase.checked) / 1000))
				: null;
	}, 1000);
	onDestroy(() => {
		gone = true;
		clearTimeout(timer);
		clearInterval(clock);
		document.removeEventListener('visibilitychange', shown);
	});
	round();

	async function copy() {
		if (!addr) return;
		copied = true;
		setTimeout(() => !gone && (copied = false), 1600);
		try {
			await navigator.clipboard.writeText(addr);
		} catch {}
	}

	const open = (e: MouseEvent) => (e.preventDefault(), router.open(after, true));
	const where = after === '/' ? 'the fleet' : 'where you were';
</script>

<main>
	<span class="mark"><Moon size={22} />phoebe</span>
	{#if phase.kind === 'signed_in'}
		{@const s = phase.session}
		<h1>Signed in</h1>
		<p>
			This {device} can open phoebe from anywhere until {date(s.viewer.expires_at)}. Each time it is
			on the tailnet, that moves on.
		</p>
		<Facts
			of={[
				['Account', s.viewer.login],
				['Device', s.viewer.device],
				['Opened as', standalone ? 'Home Screen app' : 'browser'],
				['Signed in through', name(s.via)]
			]}
		/>
		<a class="btn primary" href={after} onclick={open}>Open {where}</a>
		{#await import('#lib/push/Notifications.svelte') then m}
			<m.default name={s.viewer.device} />
		{/await}
	{:else}
		{#if phase.kind === 'refused'}
			<h1>This {device} may not sign in</h1>
			<p>
				{name(phase.via)} answered on the tailnet, but the tailnet's policy gives this {device} no access
				to phoebe.
			</p>
		{:else if expired}
			<h1>Your session ended</h1>
			<p>
				It lasts 7 days from the last time this {device} was on the tailnet. Turn on Tailscale and phoebe
				signs in by itself.
			</p>
		{:else}
			<h1>Turn on Tailscale to sign in</h1>
			<p>
				phoebe signs in by itself once this {device} is on the tailnet, and then works from anywhere for
				7 days.
			</p>
		{/if}
		<p class="status" role="status">
			{#if phase.kind === 'signing'}
				<Glyph is="ok" />Signing in through {name(phase.via)}
			{:else if phase.kind === 'refused'}
				<Glyph is="bad" />{phase.why}
			{:else if phase.checked === null}
				<Glyph is="unknown" />Looking for the tailnet
			{:else}
				<Glyph is="unknown" />{phase.failure ?? 'Not on the tailnet yet'}, checked {checked ?? 0}s
				ago
			{/if}
		</p>
		{#if phase.kind === 'refused'}
			<button class="btn" type="button" onclick={again}>Try again</button>
		{/if}
		{#if addr}
			<button class="address" type="button" onclick={copy}>
				<span class="m ell">{addr}</span><b>{copied ? 'Copied' : 'Copy'}</b>
			</button>
		{/if}
	{/if}
</main>

<style>
	main {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		align-content: center;
		gap: 16px;
		max-width: 400px;
		min-height: 100dvh;
		margin: 0 auto;
		padding: 48px 20px;
	}
	.mark {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 8px;
		font-size: 16px;
		font-weight: 600;
		letter-spacing: -0.01em;
	}
	p {
		color: var(--ink2);
		text-wrap: pretty;
	}
	.status {
		display: flex;
		align-items: center;
		gap: 10px;
		color: var(--mute);
		font-variant-numeric: tabular-nums;
	}
	.address {
		display: flex;
		align-items: center;
		gap: 12px;
		height: 44px;
		padding: 0 12px;
		border: 1px solid var(--rule);
		border-radius: 12px;
		font-size: 13px;
	}
	.address span {
		flex: 1;
		color: var(--ink2);
	}
	.address b {
		min-width: 46px;
		font-weight: 500;
		text-align: right;
	}
</style>
