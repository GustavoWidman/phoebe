<!--
	Notifications on this device: turning them on, the subscription to add to the list phoebe
	pushes to, and whether the list has it.
-->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import { signed } from '#lib/auth/access.ts';
	import Switch from '#lib/ui/Switch.svelte';
	import { ios, noun, standalone } from '#lib/ui/platform.ts';
	import { parsePushView } from '#lib/wire/parse.ts';
	import { changed } from './changed.ts';
	import {
		QUIET,
		b64url,
		bytes,
		control,
		endpointHash,
		entry,
		pretty,
		type Browser,
		type Control,
		type Local,
		type Mine,
		type Server
	} from './state.ts';

	/** `name` is the device's name in the session, which names its entry in the list */
	let { name }: { name: string } = $props();

	const word = noun();
	const supported = 'PushManager' in window && 'serviceWorker' in navigator;
	const permission = () => ('Notification' in window ? Notification.permission : 'default');

	let browser = $state.raw<Browser>({
		push: supported,
		ios: ios(),
		standalone: standalone(),
		permission: permission()
	});
	let server = $state.raw<Server>({ kind: 'loading' });
	let mine = $state.raw<Mine | null>(null);
	let local = $state.raw<Local>(QUIET);
	/** the subscription has been read, or there is none to read */
	let read = $state(!supported);
	let copied = $state(false);
	let registration: ServiceWorkerRegistration | null = null;
	/** the served key, decoded while the screen opens so a tap subscribes at once */
	let key: Uint8Array<ArrayBuffer> | null = null;
	let gone = false;

	const c: Control = $derived(read ? control(server, browser, mine, local) : { kind: 'loading' });
	const edit = $derived(server.kind === 'ok' ? server.push.edit : null);

	async function ask() {
		try {
			const res = await signed('/api/push');
			if (res.status === 404) return void (server = { kind: 'none' });
			if (!res.ok)
				return void (server = { kind: 'failed', why: `the server answered ${res.status}` });
			const push = parsePushView(await res.json(), 'push');
			key = bytes(push.key);
			server = { kind: 'ok', push };
		} catch (e) {
			server = { kind: 'failed', why: e instanceof Error ? e.message : String(e) };
		}
	}

	async function look(sub: PushSubscription | null) {
		const e = sub && entry(name, sub.toJSON());
		const k = sub?.options?.applicationServerKey;
		mine = e ? { entry: e, hash: await endpointHash(e.endpoint), key: k ? b64url(k) : null } : null;
	}

	async function start() {
		if (!supported) return;
		registration = await navigator.serviceWorker.ready;
		const [sub, was] = await Promise.all([
			registration.pushManager.getSubscription(),
			changed.read()
		]);
		await look(sub);
		local = { ...local, changed: was };
		read = true;
	}

	const why = (e: unknown) => (e instanceof Error ? e.message : String(e));

	function subscribe() {
		return registration!.pushManager.subscribe({
			userVisibleOnly: true,
			applicationServerKey: key!
		});
	}

	// Safari lets a page ask only while it handles a tap, so this subscribes before anything else
	function on() {
		if (!registration || !key) return;
		const asked = subscribe();
		local = { ...local, asking: true, failed: null, removed: null };
		asked
			.then(look, (e) => {
				if (permission() !== 'denied') local = { ...local, failed: why(e) };
			})
			.finally(() => {
				local = { ...local, asking: false };
				browser = { ...browser, permission: permission() };
			});
	}

	async function off() {
		const had = c.kind === 'on' || c.kind === 'stale' || c.kind === 'unknown';
		const sub = await registration?.pushManager.getSubscription();
		try {
			await sub?.unsubscribe();
		} catch (e) {
			return void (local = { ...local, failed: why(e) });
		}
		mine = null;
		local = { ...local, changed: false, removed: had ? name : null, failed: null };
		changed.clear().catch(() => {});
	}

	let renewing = false;

	/** a subscription made under a key the fleet no longer sends with, made again under its key */
	async function renew() {
		if (renewing) return;
		renewing = true;
		try {
			await (await registration!.pushManager.getSubscription())?.unsubscribe();
			const sub = await subscribe();
			await changed.mark().catch(() => {});
			local = { ...local, changed: true };
			await look(sub);
		} catch (e) {
			mine = null;
			local = { ...local, failed: why(e) };
		} finally {
			renewing = false;
		}
	}

	$effect(() => {
		if (c.kind === 'rotated') renew();
		else if (c.kind === 'on' && local.changed) {
			local = { ...local, changed: false };
			changed.clear().catch(() => {});
		}
	});

	async function copy(text: string) {
		copied = true;
		setTimeout(() => !gone && (copied = false), 1600);
		try {
			await navigator.clipboard.writeText(text);
		} catch {}
	}

	// while away, the person may have changed the permission in Settings, or committed the entry
	// and deployed
	const shown = () => {
		if (document.hidden) return;
		browser = { ...browser, permission: permission() };
		if (server.kind !== 'loading') ask();
		if (registration) registration.pushManager.getSubscription().then(look);
	};
	document.addEventListener('visibilitychange', shown);
	onDestroy(() => {
		gone = true;
		document.removeEventListener('visibilitychange', shown);
	});

	ask();
	start();

	const listed = $derived(
		c.kind === 'on' || c.kind === 'uncommitted' || c.kind === 'stale' || c.kind === 'unknown'
	);
	const settings = $derived(
		browser.ios ? 'Settings, Notifications, phoebe' : "this site's settings in the browser"
	);
</script>

{#if c.kind !== 'absent'}
	<section aria-busy={c.kind === 'loading'} data-push={c.kind}>
		<h2>Notifications</h2>
		{#if c.kind === 'install'}
			<p>
				Add phoebe to the Home Screen to get them: in Safari, Share, then Add to Home Screen. Then
				open it from there.
			</p>
		{:else if c.kind === 'denied'}
			<p>They are blocked for phoebe. Allow them in {settings}.</p>
		{:else}
			<Switch
				on={listed || c.kind === 'asking'}
				set={(yes) => (yes ? on() : off())}
				disabled={c.kind === 'loading' || c.kind === 'rotated' || c.kind === 'asking'}
			>
				When an alert that pages fires, and when it is over
			</Switch>
			{#if c.kind === 'off'}
				{#if c.failed}<p class="is-bad">{c.failed}</p>{/if}
				{#if c.removed}
					<p>
						The subscription list still has <b class="m">"{c.removed}"</b>. Remove it and deploy.
					</p>
					{#if edit}<pre class="m">{edit}</pre>{/if}
				{/if}
			{:else if c.kind === 'uncommitted' || c.kind === 'stale'}
				<p>
					{c.kind === 'stale'
						? `This ${word}'s subscription changed. Put this in place of its old entry in the list, and deploy.`
						: 'One step is left: add this entry to the subscription list, and deploy.'}
				</p>
				{#if edit}<pre class="m">{edit}</pre>{/if}
				<div class="entry">
					<pre class="m">{pretty(c.entry)}</pre>
					<button class="btn" type="button" onclick={() => copy(pretty(c.entry))}>
						{copied ? 'Copied' : 'Copy'}
					</button>
				</div>
			{:else if c.kind === 'unknown'}
				<p>Whether the subscription list has this {word} is not known: {c.why}.</p>
			{/if}
		{/if}
	</section>
{/if}

<style>
	h2 {
		margin-bottom: 4px;
	}
	p {
		margin-top: 6px;
		color: var(--ink2);
		font-size: 13px;
		text-wrap: pretty;
	}
	b {
		font-weight: 400;
	}
	pre {
		margin-top: 8px;
		padding: 10px 12px;
		border: 1px solid var(--rule);
		border-radius: 8px;
		font-size: 12px;
		line-height: 18px;
		overflow: auto;
		user-select: text;
		-webkit-user-select: text;
	}
	.entry {
		position: relative;
	}
	.entry .btn {
		position: absolute;
		top: 8px;
		right: 8px;
		min-width: 70px;
		background: var(--panel);
	}
	@media (max-width: 760px) {
		p {
			font-size: 15px;
		}
	}
</style>
