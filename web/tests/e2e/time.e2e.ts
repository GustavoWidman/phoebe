import type { Page } from '@playwright/test';
import { expect, test } from './fleet.ts';

const slider = (page: Page) => page.getByRole('slider', { name: 'Moment shown' });
const h1 = (page: Page) => page.getByRole('main').getByRole('heading', { level: 1 });

/** presses the timeline this far along it */
async function press(page: Page, part: number) {
	const box = (await slider(page).boundingBox())!;
	await page.mouse.click(box.x + box.width * part, box.y + box.height / 2);
}

test('a moment on the timeline takes the whole app there, and now brings it back', async ({
	page,
	fleet: _
}) => {
	await page.goto('/');
	await expect(h1(page)).toHaveText('3 things are wrong');
	await expect(slider(page)).toHaveAttribute('aria-valuetext', 'now');
	const dial = page.locator('[data-machine="lab"]').getByRole('img', { name: /^CPU/ });
	const now = await dial.getAttribute('aria-label');
	// the disk was almost full then, and a certificate about to expire
	await press(page, 0.86);
	await expect(h1(page)).toHaveText('2 things were wrong');
	await expect(slider(page)).not.toHaveAttribute('aria-valuetext', 'now');
	await expect(dial).not.toHaveAttribute('aria-label', now!);
	await expect(page).toHaveURL(/[?&]at=\d+/);
	await page.getByRole('button', { name: /^(Back to now|Now)$/ }).click();
	await expect(h1(page)).toHaveText('3 things are wrong');
	await expect(page).toHaveURL('/');
});

test('a link to a moment opens at it, on every screen', async ({ page, fleet: _ }) => {
	await page.goto('/');
	await expect(h1(page)).toHaveText('3 things are wrong');
	await press(page, 0.5);
	await expect(page).toHaveURL(/[?&]at=\d+/);
	const at = await slider(page).getAttribute('aria-valuetext');
	await page.reload();
	await expect(slider(page)).toHaveAttribute('aria-valuetext', at!);
	await page.locator('[data-machine="oracle-1"]').getByRole('link').click();
	await expect(h1(page)).toHaveText('oracle-1');
	await expect(slider(page)).toHaveAttribute('aria-valuetext', at!);
	await expect(page).toHaveURL(/\/machines\/oracle-1\?at=\d+/);
});

test('the events are a step apart', async ({ page, fleet: _ }) => {
	await page.goto('/');
	await expect(page.getByRole('main')).toContainText('What happened');
	await expect(page.getByRole('main')).toContainText('lavalink.service failed');
	if ((page.viewportSize()?.width ?? 0) < 760) await press(page, 0.95);
	await page.getByRole('button', { name: 'Earlier event' }).click();
	await expect(slider(page)).not.toHaveAttribute('aria-valuetext', 'now');
	const first = await slider(page).getAttribute('aria-valuenow');
	await page.getByRole('button', { name: 'Earlier event' }).click();
	await expect
		.poll(async () => Number(await slider(page).getAttribute('aria-valuenow')))
		.toBeLessThan(Number(first));
	await page.getByRole('button', { name: 'Later event' }).click();
	await expect(slider(page)).toHaveAttribute('aria-valuenow', first!);
});

test('the range spans every chart and the log alike', async ({ page, fleet: _ }) => {
	await page.goto('/');
	await page.getByRole('radio', { name: '7d', exact: true }).click();
	await expect(page).toHaveURL('/?range=7d');
	const volume = page.waitForResponse((r) => /logs\/volume.*range=7d/.test(r.url()));
	await page.getByRole('link', { name: 'Logs', exact: true }).click();
	await volume;
	const span = async () =>
		Number(await slider(page).getAttribute('aria-valuemax')) -
		Number(await slider(page).getAttribute('aria-valuemin'));
	expect(Math.round((await span()) / 864e5)).toBe(7);
});

test('the keyboard moves the time', async ({ page, fleet: _ }, info) => {
	test.skip(info.project.name !== 'desktop', 'a phone has no keyboard');
	await page.goto('/');
	await expect(h1(page)).toHaveText('3 things are wrong');
	await page.keyboard.press('ArrowLeft');
	await expect(slider(page)).not.toHaveAttribute('aria-valuetext', 'now');
	await page.keyboard.press('Escape');
	await expect(slider(page)).toHaveAttribute('aria-valuetext', 'now');
	await page.keyboard.press('5');
	await expect(page).toHaveURL('/?range=30d');
	await page.keyboard.press('/');
	await expect(page).toHaveURL(/\/logs/);
	await expect(page.getByRole('searchbox', { name: 'Search the log' })).toBeFocused();
});

test('a span marked out on a chart is zoomed to', async ({ page, fleet: _ }, info) => {
	test.skip(info.project.name !== 'desktop', 'a finger moves the playhead instead');
	await page.goto('/machines/oracle-1');
	const chart = page.getByRole('img', { name: 'CPU of oracle-1' });
	const box = (await chart.boundingBox())!;
	const y = box.y + box.height / 2;
	await page.mouse.move(box.x + box.width * 0.4, y);
	await page.mouse.down();
	await page.mouse.move(box.x + box.width * 0.6, y, { steps: 6 });
	await page.mouse.up();
	await expect(page).toHaveURL(/from=\d+&until=\d+|until=\d+&from=\d+/);
	const hours =
		(Number(await slider(page).getAttribute('aria-valuemax')) -
			Number(await slider(page).getAttribute('aria-valuemin'))) /
		36e5;
	expect(hours).toBeGreaterThan(4);
	expect(hours).toBeLessThan(5.6);
});

test('the past holds the machines and the alerts of then', async ({ page, fleet }) => {
	// laptop-mac was awake four hours ago, a disk was almost full and a certificate about to expire
	const at = Math.round(fleet.now / 1000) - 4 * 3600;
	await page.goto(`/?at=${at}`);
	const main = page.getByRole('main');
	await expect(main.locator('[data-machine="laptop-mac"]')).toHaveAttribute('data-kind', 'up');
	await page.goto(`/alerts?at=${at}`);
	await expect(h1(page)).toHaveText('2 alerts were firing');
	const before = main
		.locator('a, h2')
		.filter({ hasText: /Last 30 days|almost full|about to expire/ });
	await expect(before.first()).toContainText(/almost full|about to expire/);
	await expect(before.nth(2)).toHaveText('Last 30 days');
});

test('a link to the past opens on a device whose clock is far ahead', async ({ page, fleet }) => {
	// the page has only the device's clock until the stream tells the fleet's
	await page.route('**/api/stream', async (route) => {
		await new Promise((told) => setTimeout(told, 800));
		await route.continue();
	});
	await page.goto(`/?at=${Math.round(fleet.now / 1000) - 4 * 3600}`);
	const laptop = page.getByRole('main').locator('[data-machine="laptop-mac"]');
	await expect(laptop).toHaveAttribute('data-kind', 'up');
	expect(Number(await slider(page).getAttribute('aria-valuemax'))).toBeLessThanOrEqual(fleet.now);
});

test('a device whose clock is wrong opens on the right ages', async ({ page, fleet: _ }) => {
	await page.goto('/');
	const age = page.getByRole('main').locator('time').first();
	await expect(h1(page)).toHaveText('3 things are wrong');
	const told = (await age.textContent())!;
	// the page has only what the device kept
	await page.route('**/api/stream', () => {});
	await page.reload();
	await expect(age).toHaveText(told);
});

test('the month the alerts span is left with them, also after a reload', async ({
	page,
	fleet: _
}) => {
	await page.goto('/');
	await expect(h1(page)).toHaveText('3 things are wrong');
	const nav = page.getByRole('navigation', { name: 'Main' });
	await nav.getByRole('link', { name: 'Alerts' }).click();
	await expect(page).toHaveURL('/alerts?range=30d');
	await page.reload();
	await expect(h1(page)).toContainText('firing');
	await nav.getByRole('link', { name: 'Fleet' }).click();
	await expect(page).toHaveURL('/');
	await expect(page.getByRole('radio', { name: '24h', exact: true })).toBeChecked();
});
