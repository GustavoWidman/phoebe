import type { Page } from '@playwright/test';
import { expect, test } from './fleet.ts';
import { watch } from './watch.ts';

// a fleet that asks its readers to sign in, as a node does; the fixture signs in whoever asks
// on its own address, which stands in for the node's tailnet listener
test.use({ signin: true });

/** what the device keeps in IndexedDB */
const device = (page: Page) =>
	page.evaluate(async () => {
		const db = await new Promise<IDBDatabase>((ok) => {
			const r = indexedDB.open('phoebe-device', 1);
			r.onsuccess = () => ok(r.result);
		});
		const stored = await new Promise<{
			keys: CryptoKeyPair;
			session: { token: string; ended?: boolean } | null;
		}>((ok) => {
			const r = db.transaction('phoebe-device').objectStore('phoebe-device').get('this');
			r.onsuccess = () => ok(r.result);
		});
		return {
			extractable: stored.keys.privateKey.extractable,
			token: stored.session?.token ?? null,
			ended: stored.session?.ended ?? false
		};
	});

/** marks the session the device keeps as one the server no longer takes */
const end = (page: Page) =>
	page.evaluate(async () => {
		const db = await new Promise<IDBDatabase>((ok) => {
			const r = indexedDB.open('phoebe-device', 1);
			r.onsuccess = () => ok(r.result);
		});
		const store = (mode: IDBTransactionMode) =>
			db.transaction('phoebe-device', mode).objectStore('phoebe-device');
		const stored = await new Promise<{ session: object }>((ok) => {
			const r = store('readonly').get('this');
			r.onsuccess = () => ok(r.result);
		});
		stored.session = { ...stored.session, ended: true };
		await new Promise((ok) => (store('readwrite').put(stored, 'this').onsuccess = ok));
	});

const title = (page: Page) => page.getByRole('heading', { level: 1 });
const status = (page: Page) => page.getByRole('status');

test('a device without a session signs itself in on the tailnet, then opens the fleet', async ({
	page,
	fleet: _
}) => {
	await page.goto('/');
	await expect(page).toHaveURL(/\/signin$/);
	await expect(title(page)).toHaveText('Signed in');
	await expect(page.getByRole('main')).toContainText('gustavo@github');
	await expect(page.getByRole('main')).toContainText(/from anywhere until \w+/);
	const stored = await device(page);
	expect(stored.extractable).toBe(false);
	expect(stored.token).toMatch(/^v1\./);
	await page.getByRole('link', { name: 'Open the fleet' }).click();
	await expect(page).toHaveURL(/\/$/);
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things are wrong');
});

test('a device on its way to sign in sees nothing of the app first', async ({ page, fleet: _ }) => {
	const seen = await watch(page, Date.now());
	await page.goto('/');
	await expect(title(page)).toHaveText('Signed in');
	for (const state of await seen.states()) expect(state).toMatch(/^\/signin /);
});

test('signing in returns to the alert a notification opened', async ({ page, fleet: _ }) => {
	await page.goto('/signin');
	await page.getByRole('link', { name: 'Open the fleet' }).click();
	const alert = await page
		.getByRole('link', { name: /lavalink\.service failed/ })
		.first()
		.getAttribute('href');
	expect(alert).toMatch(/^\/alerts\/[0-9a-f]{16}-\d+$/);
	await end(page);
	await page.goto(alert!);
	await expect(page).toHaveURL(/\/signin$/);
	await page.getByRole('link', { name: 'Open where you were' }).click();
	await expect(page).toHaveURL(new RegExp(alert!));
	await expect(title(page)).toHaveText('lavalink.service failed');
});

test('a session past a day old renews itself unseen', async ({ page, fleet: _ }) => {
	await page.goto('/signin');
	await expect(title(page)).toHaveText('Signed in');
	const before = (await device(page)).token;
	await page.evaluate(async () => {
		const db = await new Promise<IDBDatabase>((ok) => {
			const r = indexedDB.open('phoebe-device', 1);
			r.onsuccess = () => ok(r.result);
		});
		const store = (mode: IDBTransactionMode) =>
			db.transaction('phoebe-device', mode).objectStore('phoebe-device');
		const stored = await new Promise<{ session: { iat: number } }>((ok) => {
			const r = store('readonly').get('this');
			r.onsuccess = () => ok(r.result);
		});
		stored.session.iat -= 25 * 60 * 60 * 1000;
		await new Promise((ok) => (store('readwrite').put(stored, 'this').onsuccess = ok));
	});
	const renewed = page.waitForRequest((r) => r.url().endsWith('/auth/session'));
	await page.goto('/');
	await renewed;
	await expect.poll(async () => (await device(page)).token).not.toBe(before);
	await expect(page).toHaveURL(/\/$/);
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things are wrong');
});

test('a session the server stops taking ends on the sign-in screen', async ({ page, fleet: _ }) => {
	await page.goto('/signin');
	await expect(title(page)).toHaveText('Signed in');
	await page.route('**/auth/ping', (r) => r.abort('connectionrefused'));
	await page.route('**/api/stream', (r) => r.fulfill({ status: 401, body: '' }));
	// the fleet opens on a session the device still holds, which the server refuses
	await page.goto('/');
	await expect(page).toHaveURL(/\/signin$/);
	await expect(title(page)).toHaveText('Your session ended');
	await expect(status(page)).toContainText(/Not on the tailnet yet, checked \ds\s+ago/);
	expect((await device(page)).ended).toBe(true);
});

test('a stream that says its session expired ends on the sign-in screen', async ({
	page,
	fleet: _
}) => {
	await page.goto('/signin');
	await expect(title(page)).toHaveText('Signed in');
	await page.route('**/auth/ping', (r) => r.abort('connectionrefused'));
	await page.route('**/api/stream', (r) =>
		r.fulfill({
			status: 200,
			headers: { 'content-type': 'text/event-stream' },
			body: 'event: expired\ndata: {"kind":"expired"}\n\n'
		})
	);
	await page.goto('/');
	await expect(page).toHaveURL(/\/signin$/);
	await expect(title(page)).toHaveText('Your session ended');
});

test('a device the tailnet policy keeps out is told so, and asks again only when told to', async ({
	page,
	fleet: _
}) => {
	let asked = 0;
	await page.route('**/auth/session', (r) => {
		asked++;
		return r.fulfill({ status: 403, body: 'the tailnet policy grants no access' });
	});
	await page.goto('/signin');
	await expect(title(page)).toContainText('may not sign in');
	await expect(status(page)).toContainText('the tailnet policy grants no access');
	await page.waitForTimeout(3500);
	expect(asked).toBe(1);
	await page.getByRole('button', { name: 'Try again' }).click();
	await expect.poll(() => asked).toBe(2);
});

test('off the tailnet it keeps asking, and says when it last did', async ({ page, fleet: _ }) => {
	await page.route('**/auth/ping', (r) => r.abort('connectionrefused'));
	await page.goto('/signin');
	await expect(title(page)).toHaveText('Turn on Tailscale to sign in');
	await expect(page.getByRole('button', { name: /Copy/ })).toContainText('http://127.0.0.1:');
	await expect(status(page)).toContainText(/Not on the tailnet yet, checked \ds\s+ago/);
});
