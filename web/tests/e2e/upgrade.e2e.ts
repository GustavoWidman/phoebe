import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Page } from '@playwright/test';
import { SCHEMA } from '../../src/lib/wire/parse.ts';
import { expect, test } from './fleet.ts';

test.use({ serviceWorkers: 'allow' });

/** the page of the build before, which loads a script the new build does not have */
const PAGE = `<!doctype html><h1>the build before</h1>
<script type="module" src="/assets/index-before.js"></script>`;
const SCRIPT = `navigator.serviceWorker.register('/service-worker.js');`;

/** the worker of the build before: it kept `files` in `cache` and answers with them */
const worker = (cache: string, files: string[]) => `
addEventListener('install', (e) =>
	e.waitUntil(caches.open('${cache}').then((c) => c.addAll(
		${JSON.stringify(files)}.map((path) => new Request(path, { cache: 'reload' }))))));
addEventListener('fetch', (e) => {
	const path = e.request.mode === 'navigate' ? '/' : new URL(e.request.url).pathname;
	if (!path.startsWith('/api/')) e.respondWith(caches.match(path).then((r) => r ?? fetch(e.request)));
});`;

const ANOTHER_CONTRACT = 'phoebe-0123456789ab';
const THIS_CONTRACT = `phoebe-${SCHEMA}-0123456789ab`;
const WHOLE = ['/', '/assets/index-before.js'];

type Front = {
	url: string;
	/** which paths a node with the build before still answers for */
	before: (path: string) => boolean;
};
let server: Server | undefined;
test.afterEach(() => {
	server?.closeAllConnections();
	server?.close();
});

/** the site as a browser reaches it: some nodes have the new build, some the one before */
async function site(base: string, sw: string): Promise<Front> {
	const front: Front = { url: '', before: () => true };
	server = createServer(async (req, res) => {
		const path = req.url!;
		if (!path.startsWith('/api/') && front.before(path)) {
			const [type, body] =
				path === '/service-worker.js'
					? ['text/javascript', sw]
					: path === '/assets/index-before.js'
						? ['text/javascript', SCRIPT]
						: // a node that does not know a file answers with its page
							['text/html', PAGE];
			res.setHeader('content-type', type);
			return void res.end(body);
		}
		const answer = await fetch(base + path);
		res.statusCode = answer.status;
		for (const name of ['content-type', 'cache-control'])
			if (answer.headers.has(name)) res.setHeader(name, answer.headers.get(name)!);
		if (answer.body) for await (const part of answer.body) res.write(part);
		res.end();
	}).listen(0, '127.0.0.1');
	await new Promise((ok) => server!.once('listening', ok));
	front.url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/`;
	return front;
}

const title = (page: Page) => page.getByRole('heading', { level: 1 });
const isNew = (page: Page) =>
	expect(title(page)).toHaveText('3 things are wrong', { timeout: 20_000 });
const isBefore = (page: Page) => expect(title(page)).toHaveText('the build before');

/** opens the site, without waiting for a page that a new build may be about to replace */
const open = (page: Page, front: Front) => page.goto(front.url, { waitUntil: 'commit' });

/** opens the site with the build before, and leaves its worker in charge */
async function install(page: Page, front: Front) {
	await open(page, front);
	await page.evaluate(() => navigator.serviceWorker.ready.then(() => undefined));
	await isBefore(page);
}

/** has the browser look for a new build; whether it got one in */
const look = (page: Page) =>
	page.evaluate(async () => {
		const reg = (await navigator.serviceWorker.getRegistration())!;
		await reg.update().catch(() => {});
		const incoming = reg.installing;
		if (incoming)
			await new Promise((ok) => {
				const settled = () => incoming.state !== 'installing' && ok(undefined);
				incoming.addEventListener('statechange', settled);
				settled();
			});
		return !!reg.waiting;
	});

test('an app the server no longer speaks to becomes the new one by itself', async ({
	page,
	fleet
}) => {
	const front = await site(fleet.base, worker(ANOTHER_CONTRACT, WHOLE));
	await install(page, front);
	front.before = () => false;
	// the worker still opens the build it has, until the new one is in
	await open(page, front);
	await isNew(page);
	await expect(page).toHaveURL(front.url);
});

for (const [what, lags] of [
	['the page', (path: string) => path === '/'],
	['a script', (path: string) => /^\/assets\/Logs-.*\.js$/.test(path)]
] as const)
	test(`a release that has not reached the node that answers for ${what} waits until it has`, async ({
		page,
		fleet
	}) => {
		const front = await site(fleet.base, worker(ANOTHER_CONTRACT, WHOLE));
		await install(page, front);
		front.before = lags;
		expect(await look(page)).toBe(false);
		await open(page, front);
		await isBefore(page);
		// nothing of the build that did not come whole is left behind
		expect(await page.evaluate(() => caches.keys())).toEqual([ANOTHER_CONTRACT]);

		front.before = () => false;
		await open(page, front);
		await isNew(page);
	});

test('a build that was kept with the page of another gives way to the next one', async ({
	page,
	fleet
}) => {
	// its script is not among what it kept, so it runs an app that is no longer there
	const front = await site(fleet.base, worker(THIS_CONTRACT, ['/']));
	await install(page, front);
	front.before = () => false;
	await open(page, front);
	await isNew(page);
});

test('a build that works stays on the screen while the next one waits', async ({ page, fleet }) => {
	const front = await site(fleet.base, worker(THIS_CONTRACT, WHOLE));
	await install(page, front);
	front.before = () => false;
	expect(await look(page)).toBe(true);
	await isBefore(page);
});
