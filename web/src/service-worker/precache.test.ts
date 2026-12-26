import { describe, expect, test } from 'vitest';
import { precacheRequests, whole } from './precache.ts';

describe('a build precaches from the network', () => {
	const requests = precacheRequests(['/', '/assets/index-abc.js'], 'https://phoebe.example');

	test('past the browser cache, which may hold an older page', () => {
		expect(requests.map((r) => r.cache)).toEqual(['reload', 'reload']);
	});

	test("at the worker's own origin", () => {
		expect(requests.map((r) => r.url)).toEqual([
			'https://phoebe.example/',
			'https://phoebe.example/assets/index-abc.js'
		]);
	});
});

describe('a build is kept whole or not at all', () => {
	const file = (type: string, body = '', status = 200) =>
		new Response(body, { status, headers: { 'content-type': type } });
	const page = (entry: string) =>
		file(
			'text/html; charset=utf-8',
			`<link rel="icon" href="/favicon.svg"><link rel="stylesheet" crossorigin href="/assets/index-c.css"><script type="module" crossorigin src="${entry}"></script>`
		);
	const build = (changed: [string, Response][] = []) =>
		new Map([
			['/', page('/assets/index-new.js')],
			['/assets/index-new.js', file('text/javascript')],
			['/assets/index-c.css', file('text/css')],
			['/assets/Logs-new.js', file('text/javascript')],
			['/favicon.svg', file('image/svg+xml')],
			...changed
		]);

	test('every file from nodes that have it', async () => {
		expect(await whole(build())).toBe(true);
	});

	test('with a script Cloudflare added to the page', async () => {
		const shell = await page('/assets/index-new.js').text();
		const added = file('text/html', `${shell}<script src="/cdn-cgi/scripts/x.min.js"></script>`);
		expect(await whole(build([['/', added]]))).toBe(true);
	});

	test('not with the page of a node that has another build', async () => {
		expect(await whole(build([['/', page('/_app/immutable/index-old.js')]]))).toBe(false);
	});

	test('not with a page in place of a script, even one only some screen loads', async () => {
		const wrong = page('/_app/immutable/index-old.js');
		expect(await whole(build([['/assets/Logs-new.js', wrong]]))).toBe(false);
	});

	test('not with a file no node had', async () => {
		const missing = file('text/plain', '', 404);
		expect(await whole(build([['/assets/Logs-new.js', missing]]))).toBe(false);
	});

	test('not without its page', async () => {
		const files = build();
		files.delete('/');
		expect(await whole(files)).toBe(false);
	});
});
