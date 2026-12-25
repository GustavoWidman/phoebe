import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test } from './fleet.ts';

test.skip(({ browserName }) => browserName !== 'chromium', 'Playwright drives workers there alone');
test.use({ serviceWorkers: 'allow' });

/** a build from before the server's contract changed: a shell and the worker that keeps it */
const SHELL = `<!doctype html><h1>the build before</h1>
<script>navigator.serviceWorker.register('/service-worker.js')</script>`;
const WORKER = `
const CACHE = 'phoebe-0123456789ab';
addEventListener('install', (e) =>
	e.waitUntil(caches.open(CACHE).then((c) => c.addAll([new Request('/', { cache: 'reload' })]))));
addEventListener('fetch', (e) => {
	if (e.request.mode === 'navigate') e.respondWith(caches.match('/'));
});`;

let front: Server;
test.afterEach(() => void front.close());

test('an app the server no longer speaks to becomes the new one by itself', async ({
	page,
	fleet
}) => {
	let upgraded = false;
	front = createServer(async (req, res) => {
		const worker = req.url === '/service-worker.js';
		if (!upgraded && (worker || req.url === '/')) {
			res.setHeader('content-type', worker ? 'text/javascript' : 'text/html');
			return void res.end(worker ? WORKER : SHELL);
		}
		const answer = await fetch(fleet.base + req.url);
		res.statusCode = answer.status;
		for (const name of ['content-type', 'cache-control'])
			if (answer.headers.has(name)) res.setHeader(name, answer.headers.get(name)!);
		if (answer.body) for await (const part of answer.body) res.write(part);
		res.end();
	}).listen(0, '127.0.0.1');
	await new Promise((ok) => front.once('listening', ok));
	const base = `http://127.0.0.1:${(front.address() as AddressInfo).port}/`;

	const title = page.getByRole('heading', { level: 1 });
	await page.goto(base);
	await page.evaluate(() => navigator.serviceWorker.ready.then(() => undefined));
	upgraded = true;
	// the worker still opens the build it has, until the new one is in
	await page.goto(base);
	await expect(title).toHaveText('3 things are wrong', { timeout: 20_000 });
	await expect(page).toHaveURL(base);
});
