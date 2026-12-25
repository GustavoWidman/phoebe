import type { Page } from '@playwright/test';
import { CLEAR, expect, test } from './fleet.ts';
import { watch } from './watch.ts';

const SCREENS = [
	'/',
	'/machines/oracle-1',
	'/machines/laptop-mac',
	'/machines/oracle-2/services/portfolio',
	'/alerts',
	'/logs',
	'/device'
];

/** whether anything reaches past the sides of the screen */
const wide = (page: Page) =>
	page.evaluate(() => {
		const main = document.querySelector('main')!;
		return Math.max(
			document.documentElement.scrollWidth - innerWidth,
			main.scrollWidth - main.clientWidth
		);
	});

test('a screen comes up once, whole, and nothing on it moves after', async ({ page, fleet }) => {
	const ids = await fleet.alerts();
	const seen = await watch(page, fleet.now);
	for (const path of [...SCREENS, `/alerts/${ids.UnitFailed}`]) {
		await page.goto(path);
		await expect(page.getByRole('main')).not.toBeEmpty();
		await page.waitForTimeout(1200);
		const states = await seen.states();
		// a screen that came up does not empty, nor come up again under another name
		expect(states.filter((s) => !s.endsWith(' empty'))).toHaveLength(1);
		expect(states.at(-1)).not.toMatch(/ empty$/);
		expect(await seen.shifts()).toEqual([]);
		expect(await wide(page)).toBeLessThanOrEqual(0);
	}
});

test('going around the app shows each screen at once', async ({ page, fleet }) => {
	const seen = await watch(page, fleet.now);
	await page.goto('/');
	await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
	// the other screens load once the first is up
	await page.waitForTimeout(1200);
	const nav = page.getByRole('navigation', { name: 'Main' });
	await page.locator('[data-machine="oracle-1"]').getByRole('link').click();
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('oracle-1');
	await nav.getByRole('link', { name: 'Logs' }).click();
	await expect(page.getByRole('log')).toBeVisible();
	await nav.getByRole('link', { name: 'Alerts' }).click();
	await expect(page.getByRole('heading', { name: 'Last 30 days' })).toBeVisible();
	await nav.getByRole('link', { name: 'Fleet' }).click();
	await expect(page.locator('[data-machine="oracle-1"]')).toBeVisible();
	expect((await seen.states()).filter((s) => s.endsWith(' empty')).length).toBeLessThanOrEqual(1);
});

test('a fleet that lives moves its numbers and nothing else', async ({ page, fleet }) => {
	const seen = await watch(page, fleet.now);
	for (const path of ['/', '/machines/oracle-1', '/logs']) {
		await fleet.seek(CLEAR, 0);
		await page.goto(path);
		await expect(page.getByRole('main')).not.toBeEmpty();
		await page.waitForTimeout(800);
		await fleet.seek(CLEAR, 10);
		const before = await page
			.locator('main h1, main h2')
			.evaluateAll((all) => all.map((h) => h.getBoundingClientRect().top));
		await page.waitForTimeout(5000);
		const after = await page
			.locator('main h1, main h2')
			.evaluateAll((all) => all.map((h) => h.getBoundingClientRect().top));
		expect(after.slice(0, 2)).toEqual(before.slice(0, 2));
		expect(await seen.shifts()).toEqual([]);
	}
});

test('a second visit opens on the fleet it remembers', async ({ page, fleet: _ }) => {
	await page.goto('/');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things are wrong');
	await page.waitForTimeout(1500);
	// the stream does not answer this time, so what shows is what was remembered
	await page.route('**/api/stream', () => {});
	await page.reload();
	await expect(page.locator('[data-machine="oracle-1"]')).toBeVisible();
});

test('the page keeps still under a finger on the timeline', async ({ page, fleet: _ }) => {
	await page.goto('/');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things are wrong');
	const machines = page.getByRole('main').getByRole('heading', { name: 'Machines' });
	const top = async () => Math.round((await machines.boundingBox())!.y);
	const { x, y, width } = (await page.getByRole('slider', { name: 'Moment shown' }).boundingBox())!;
	const held = await top();
	await page.mouse.move(x + width - 4, y + 20);
	await page.mouse.down();
	for (let part = 0.98; part > 0.5; part -= 0.04) {
		await page.mouse.move(x + width * part, y + 20);
		await page.waitForTimeout(50);
		expect(await top()).toBe(held);
	}
	await page.mouse.up();
});

test('a screen gone back to, or loaded again, is where it was left', async ({
	page,
	fleet: _
}, info) => {
	const phone = info.project.name === 'phone';
	const scrolls = () =>
		page.evaluateHandle(
			(phone) => (phone ? document.scrollingElement! : document.querySelector('main')!),
			phone
		);
	const top = async () => Math.round(await (await scrolls()).evaluate((e) => e.scrollTop));
	await page.goto('/');
	await expect(page.getByRole('main')).toContainText('lavalink.service failed');
	await (await scrolls()).evaluate((e) => (e.scrollTop = 300));
	await expect.poll(top).toBe(300);
	await page.getByRole('link', { name: 'This device' }).click();
	await expect(page).toHaveURL('/device');
	await page.goBack();
	await expect(page).toHaveURL('/');
	await expect.poll(top).toBe(300);
	await page.reload();
	await expect.poll(top).toBe(300);
});
