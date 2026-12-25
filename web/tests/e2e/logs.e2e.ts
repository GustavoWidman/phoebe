import type { Page } from '@playwright/test';
import { expect, test } from './fleet.ts';

const search = (page: Page) => page.getByRole('searchbox', { name: 'Search the log' });
const log = (page: Page) => page.getByRole('log', { name: 'Log lines' });
/** scrolls the log, which on the phone is the page itself; how far down it is then */
const scroll = (page: Page, by: number) =>
	log(page).evaluate((el, by) => {
		const scroller = innerWidth <= 760 ? document.scrollingElement! : el;
		scroller.scrollTop += by;
		return scroller.scrollTop;
	}, by);
const lines = (page: Page) => log(page).locator('[data-id]');

test('a search marks what it found, and stays in the address', async ({ page, fleet: _ }) => {
	await page.goto('/logs');
	await expect(lines(page).first()).toBeVisible();
	await search(page).fill('unreachable');
	await expect(log(page).locator('mark').first()).toHaveText('unreachable');
	await expect(page).toHaveURL('/logs?q=unreachable');
	await expect(lines(page).filter({ hasNotText: 'unreachable' })).toHaveCount(0);
	await search(page).fill('nothing says this');
	await expect(page.getByText('No line matches')).toBeVisible();
	await page.getByRole('button', { name: 'Clear the search' }).last().click();
	await expect(lines(page).first()).toBeVisible();
	await expect(page).toHaveURL('/logs');
});

test('a search the server cannot read says why', async ({ page, fleet: _ }) => {
	await page.goto('/logs');
	await expect(lines(page).first()).toBeVisible();
	await search(page).fill('/(/');
	await expect(page.getByText('/(/ is not a regular expression: unclosed group')).toBeVisible();
	await expect(lines(page)).toHaveCount(0);
});

test('a search that got no answer says so in place of the lines before it', async ({
	page,
	fleet: _
}) => {
	await page.goto('/logs');
	await expect(lines(page).first()).toBeVisible();
	await page.route(/\/api\/logs\?.*q=/, (r) => r.fulfill({ status: 503, body: '' }));
	await search(page).fill('unreachable');
	await expect(page.getByText('the server answered 503')).toBeInViewport();
	await expect(lines(page)).toHaveCount(0);
	await page.unroute(/\/api\/logs\?.*q=/);
	// it is asked again without the reader doing anything
	await expect(log(page).locator('mark').first()).toHaveText('unreachable', { timeout: 10_000 });
	await expect(page.getByText('the server answered 503')).toHaveCount(0);
});

test('a node that stops answering is asked again now and then, not at once', async ({
	page,
	fleet: _
}) => {
	let asked = 0;
	await page.goto('/logs');
	await expect(lines(page).first()).toBeVisible();
	await page.route(/\/api\/logs\?.*before=/, (r) => {
		asked++;
		return r.abort('connectionrefused');
	});
	await expect
		.poll(async () => {
			await scroll(page, 4000);
			return asked;
		})
		.toBe(1);
	await expect(log(page)).toContainText('No node answered');
	await page.waitForTimeout(2000);
	expect(asked).toBe(1);
});

test('the log narrows to machines, units and levels', async ({ page, fleet: _ }, info) => {
	await page.goto('/logs');
	const phone = info.project.name === 'phone';
	if (phone) await page.getByRole('button', { name: 'Machine', exact: true }).click();
	await page.getByRole('checkbox', { name: 'oracle-1' }).click();
	await expect(page).toHaveURL('/logs?machine=oracle-1');
	if (phone) {
		await page.getByRole('button', { name: 'Close' }).click();
		await expect(page.getByRole('dialog')).toHaveCount(0);
		await page.getByRole('button', { name: 'Unit', exact: true }).click();
	}
	await page.getByRole('searchbox', { name: 'Find a unit or service' }).fill('lava');
	await page.getByRole('checkbox', { name: 'lavalink' }).click();
	await expect(page).toHaveURL('/logs?machine=oracle-1&unit=lavalink.service');
	if (phone) await page.getByRole('button', { name: 'Close' }).click();
	await page
		.getByRole('radiogroup', { name: 'Least severe level' })
		.getByRole('radio', { name: /^Error/ })
		.click();
	await expect(log(page)).toContainText('OutOfMemoryError');
	await expect(log(page).locator('[data-id]:not([data-level=error])')).toHaveCount(0);
});

test('what narrows the log reads whole on every phone', async ({ page, fleet: _ }, info) => {
	test.skip(info.project.name === 'desktop', 'the phone alone folds them into buttons');
	for (const width of [320, 360, 390]) {
		await page.setViewportSize({ width, height: 700 });
		for (const [query, names] of [
			['', ['Machine', 'Unit']],
			['?machine=oracle-1,oracle-2&unit=sshd.service,rspamd.service', ['2 machines', '2 units']]
		] as const) {
			await page.goto(`/logs${query}`);
			for (const name of names) {
				const words = page.getByRole('button', { name, exact: true }).locator('span');
				await expect(words).toBeVisible();
				expect(await words.evaluate((e) => e.scrollWidth - e.clientWidth)).toBe(0);
			}
			const total = page.getByText(/^[\d,]+ lines$/);
			await expect(total).toBeVisible();
			// on one line
			expect((await total.boundingBox())!.height).toBe(20);
		}
	}
});

test('no count stands beside a machine that the total of the window belies', async ({
	page,
	fleet: _
}, info) => {
	const sources = page.waitForResponse(/\/api\/logs\/sources/);
	await page.goto('/logs?range=1h&machine=lab');
	await (await sources).finished();
	await expect(page.getByText(/^\d+ lines$/)).toBeVisible();
	if (info.project.name === 'phone') await page.getByRole('button', { name: 'lab' }).click();
	const lab = page
		.getByRole('listitem')
		.filter({ has: page.getByRole('checkbox', { name: 'lab' }) });
	await expect(lab).toBeVisible();
	await page.waitForTimeout(300);
	expect((await lab.textContent())!.replace(/\s+/g, ' ').trim()).toBe('lab Hide');
});

test('the log follows what is written, and holds still while one reads', async ({
	page,
	fleet
}) => {
	await page.goto('/logs');
	const first = lines(page).first();
	const was = await first.getAttribute('data-id');
	await fleet.seek(0, 20);
	await expect(first).not.toHaveAttribute('data-id', was!, { timeout: 20_000 });
	await page.getByRole('switch', { name: 'Follow' }).click();
	const held = await first.getAttribute('data-id');
	await page.waitForTimeout(2500);
	await expect(first).toHaveAttribute('data-id', held!);
	await page.getByRole('switch', { name: 'Follow' }).click();
	await expect(first).not.toHaveAttribute('data-id', held!, { timeout: 20_000 });
});

test('lines that arrive while one is open wait behind a button', async ({ page, fleet }, info) => {
	test.skip(info.project.name === 'phone', 'an open line covers the log there');
	await page.goto('/logs');
	const first = lines(page).first();
	const was = await first.getAttribute('data-id');
	await first.click();
	const line = page.getByRole('complementary', { name: 'Log line' });
	await expect(line).toBeVisible();
	await fleet.seek(0, 20);
	const waiting = log(page).getByRole('button', { name: /^\d+ new lines?$/ });
	await expect(waiting).toBeVisible({ timeout: 20_000 });
	await expect(first).toHaveAttribute('data-id', was!);
	await waiting.click();
	await expect(first).not.toHaveAttribute('data-id', was!);
	await expect(line).toBeVisible();
});

test('a line opens whole, with what its unit wrote around it', async ({ page, fleet: _ }, info) => {
	await page.goto('/logs?q=unreachable');
	await lines(page).first().click();
	const line =
		info.project.name === 'phone'
			? page.getByRole('dialog', { name: 'Log line' })
			: page.getByRole('complementary', { name: 'Log line' });
	await expect(line).toContainText('connection refused');
	await expect(line).toContainText('Around it in rocky-bot');
	await expect.poll(() => line.getByRole('listitem').count()).toBeGreaterThan(5);
	await line.getByRole('button', { name: 'Only this unit' }).click();
	await expect(page).toHaveURL('/logs?q=unreachable&machine=oracle-1&unit=rocky-bot.service');
});

test('at a moment in the past the log reads around it', async ({ page, fleet: _ }) => {
	await page.goto('/logs');
	await expect(lines(page).first()).toBeVisible();
	const box = (await page.getByRole('slider', { name: 'Moment shown' }).boundingBox())!;
	await page.mouse.click(box.x + box.width * 0.6, box.y + box.height / 2);
	await expect(log(page).getByRole('button', { name: 'Show what came after' })).toBeVisible();
	const moment = log(page).locator('.moment');
	await expect(moment).toBeInViewport();
	const first = await lines(page).first().getAttribute('data-id');
	await log(page).getByRole('button', { name: 'Show what came after' }).click();
	await expect(lines(page).first()).not.toHaveAttribute('data-id', first!);
	await expect(moment).toBeInViewport();
	const was = await scroll(page, 600);
	await page.waitForTimeout(400);
	expect(await scroll(page, 0)).toBe(was);
});

test('a search with no line before the moment still shows the ones after it', async ({
	page,
	fleet
}, info) => {
	const at = Math.round(fleet.now / 1000) - 4 * 3600;
	await page.goto(`/logs?q=OutOfMemoryError&at=${at}`);
	const after = log(page).getByRole('button', { name: 'Show what came after' });
	if (info.project.name === 'phone') {
		await expect(page.getByText('No line matches before 11:42:00')).toBeVisible();
		await after.click();
	}
	await expect(lines(page).first()).toContainText('OutOfMemoryError');
	await expect(page.getByText('No line matches')).toHaveCount(0);
	// and there are no more to offer
	await expect(after).toHaveCount(0);
});

test('the log is where it was left, gone back to or reloaded', async ({ page, fleet }, info) => {
	test.skip(info.project.name === 'phone', 'the page scrolls there, not the log');
	const top = () => scroll(page, 0);
	const past = Math.round(fleet.now / 1000) - 4 * 3600;
	// further than one page of lines goes, and before the moment the log is around
	for (const [path, down] of [
		['/logs', 9000],
		[`/logs?at=${past}`, 2600]
	] as const) {
		await page.goto(path);
		await expect(lines(page).first()).toBeVisible();
		await expect.poll(async () => scroll(page, down - (await top()))).toBe(down);
		await page
			.getByRole('navigation', { name: 'Main' })
			.getByRole('link', { name: 'Alerts' })
			.click();
		await expect(log(page)).toHaveCount(0);
		await page.goBack();
		await expect.poll(top).toBe(down);
		await page.reload();
		await expect.poll(top).toBe(down);
	}
	// another search was not left anywhere: it starts at the moment
	await search(page).fill('poll');
	await expect(log(page).locator('mark').first()).toBeVisible();
	await expect(log(page).locator('.moment')).toBeInViewport();
});

test('lines that arrive leave the page where it is scrolled to', async ({
	page,
	fleet: _
}, info) => {
	test.skip(info.project.name === 'desktop', 'the log scrolls there, not the page');
	let answer = () => {};
	const held = new Promise<void>((ok) => (answer = ok));
	await page.route(/\/api\/logs\?/, (r) => held.then(() => r.continue()));
	await page.goto('/logs');
	await expect(search(page)).toBeVisible();
	await page.addStyleTag({ content: 'main { min-height: 4000px }' });
	const was = await scroll(page, 1500);
	expect(was).toBe(1500);
	answer();
	await expect(lines(page).first()).toBeAttached();
	await page.waitForTimeout(300);
	expect(await scroll(page, 0)).toBe(was);
});

test('a link to a moment asks for no lines but its own', async ({ page, fleet }) => {
	const asked: string[] = [];
	page.on('request', (r) => r.url().includes('/api/logs?') && asked.push(r.url()));
	await page.goto(`/logs?at=${Math.round(fleet.now / 1000) - 4 * 3600}`);
	await expect(lines(page).first()).toBeVisible();
	expect(asked.filter((url) => !/[?&](to|from)=/.test(url))).toEqual([]);
});

test('the lines of a long scroll neither overlap nor leave gaps', async ({ page, fleet: _ }) => {
	await page.goto('/logs');
	await expect(lines(page).first()).toBeVisible();
	for (let i = 1; i <= 12; i++) {
		await scroll(page, 700);
		await page.waitForTimeout(80);
		// where the reader scrolled to is where the list stays, while older lines come in below
		expect(await scroll(page, 0)).toBeGreaterThan(i * 700 - 100);
		const gaps = await lines(page).evaluateAll((all) => {
			const boxes = all.map((l) => l.getBoundingClientRect());
			return boxes.slice(1).map((b, i) => b.top - boxes[i].bottom);
		});
		expect(gaps.length).toBeGreaterThan(8);
		// a day's heading stands between two of them
		for (const gap of gaps) expect(gap === 34 || Math.abs(gap) < 0.6).toBe(true);
	}
});
