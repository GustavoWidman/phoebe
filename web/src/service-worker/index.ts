/**
 * Keeps phoebe opening without the network. Each build precaches itself under its own cache and
 * serves every navigation from the cached shell, so a launch never waits on a node; `/api` is
 * left to the network. A new build installs in the background and takes over at the next launch,
 * or as soon as nobody looks at the app. One that speaks another contract with the server takes
 * over at once, since the build before it cannot read what the server says any more.
 *
 * It also shows phoebe's notifications where the browser does not show them by itself, and a
 * tap on one opens the alert it names, in the window already open if there is one.
 */
/// <reference lib="webworker" />
import { markChanged } from './changed.ts';
import { notice, target, type Navigate } from './notice.ts';
import { precacheRequests } from './precache.ts';

const sw = self as unknown as ServiceWorkerGlobalScope;

// the build writes these in once it knows every file it made
const BUILD = '__PHOEBE_BUILD__';
const FILES: string[] = JSON.parse('__PHOEBE_FILES__');

/** what every cache of a build that speaks this build's contract begins with */
const SPEAKS = `phoebe-__PHOEBE_SCHEMA__-`;
const CACHE = SPEAKS + BUILD;
const SHELL = '/';
const PRECACHE = [SHELL, ...FILES];
const precached = new Set(PRECACHE);

sw.addEventListener('install', (event) => {
	event.waitUntil(
		(async () => {
			const cache = await caches.open(CACHE);
			await cache.addAll(precacheRequests(PRECACHE, sw.location.origin));
			if ((await earlier()).some(foreign)) await sw.skipWaiting();
		})()
	);
});

/** the caches of the builds before this one */
const earlier = async () =>
	(await caches.keys()).filter((key) => key.startsWith('phoebe-') && key !== CACHE);
const foreign = (key: string) => !key.startsWith(SPEAKS);

/** told by the app to take over, which it says as it leaves the screen */
let told = false;
sw.addEventListener('message', (event) => {
	if ((event.data as { kind?: unknown } | null)?.kind !== 'take over') return;
	event.waitUntil(
		(async () => {
			const windows = await sw.clients.matchAll({ type: 'window', includeUncontrolled: true });
			if (windows.some((w) => w.visibilityState === 'visible')) return;
			told = true;
			await sw.skipWaiting();
		})()
	);
});

sw.addEventListener('activate', (event) => {
	event.waitUntil(
		(async () => {
			const old = await earlier();
			await Promise.all(old.map((key) => caches.delete(key)));
			if (!told && !old.some(foreign)) return;
			await sw.clients.claim();
			const windows = await sw.clients.matchAll({ type: 'window' });
			// not waited for: a page asks this worker for itself, which answers once it is active
			for (const w of windows) w.navigate(w.url).catch(() => {});
		})()
	);
});

sw.addEventListener('fetch', (event) => {
	const { request } = event;
	if (request.method !== 'GET') return;
	const url = new URL(request.url);
	if (url.origin !== sw.location.origin || url.pathname.startsWith('/api/')) return;
	if (request.mode === 'navigate') event.respondWith(fromCache(SHELL, request));
	else if (precached.has(url.pathname)) event.respondWith(fromCache(url.pathname, request));
});

async function fromCache(key: string, request: Request): Promise<Response> {
	const cache = await caches.open(CACHE);
	return (await cache.match(key)) ?? fetch(request);
}

sw.addEventListener('push', (event) => {
	const n = notice(event.data?.text() ?? null, sw.location.origin);
	event.waitUntil(
		sw.registration.showNotification(n.title, {
			body: n.body,
			tag: n.tag,
			icon: '/icons/icon-192.png',
			data: { navigate: n.navigate },
			...(n.timestamp === undefined ? {} : { timestamp: n.timestamp })
		} as NotificationOptions)
	);
});

sw.addEventListener('notificationclick', (event) => {
	event.notification.close();
	const data = event.notification.data as { navigate?: unknown } | null;
	event.waitUntil(open(target(data?.navigate, sw.location.origin)));
});

/** focuses a window of the app and takes it to `path`, or opens one there */
async function open(path: string) {
	const windows = await sw.clients.matchAll({ type: 'window', includeUncontrolled: true });
	const mine = windows.find((w) => new URL(w.url).origin === sw.location.origin);
	if (!mine) return void (await sw.clients.openWindow(path));
	mine.postMessage({ kind: 'navigate', path } satisfies Navigate);
	await mine.focus().catch(() => {});
}

// the browser replaced the subscription, so the list holds one that no longer reaches this
// device: the app shows the new one to put in its place
sw.addEventListener('pushsubscriptionchange', (event) => {
	const e = event as Event & {
		waitUntil(p: Promise<unknown>): void;
		oldSubscription?: PushSubscription | null;
		newSubscription?: PushSubscription | null;
	};
	e.waitUntil(
		(async () => {
			const options = e.oldSubscription?.options;
			if (!e.newSubscription && options?.applicationServerKey)
				await sw.registration.pushManager
					.subscribe({ userVisibleOnly: true, applicationServerKey: options.applicationServerKey })
					.catch(() => {});
			await markChanged().catch(() => {});
		})()
	);
});
