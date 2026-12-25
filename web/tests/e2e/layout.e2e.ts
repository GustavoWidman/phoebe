import type { Page } from '@playwright/test';
import { expect, test } from './fleet.ts';

const box = async (page: Page, selector: string) =>
	(await page.locator(selector).first().boundingBox())!;

test.describe('on a phone', () => {
	test.skip(({ browserName }) => browserName !== 'webkit', 'the phone layout');

	test('the app fills the screen from edge to edge', async ({ page, fleet: _ }) => {
		await page.goto('/');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		const head = await box(page, 'header');
		const dock = await box(page, '.dock');
		expect(head.y).toBe(0);
		expect(dock.y + dock.height).toBe(844);
		expect(dock.width).toBe(390);
		await page.evaluate(() => scrollTo(0, 900));
		await expect.poll(async () => (await box(page, 'header')).y).toBe(0);
		expect((await box(page, '.dock')).y).toBe(dock.y);
		// the end of the page clears the dock
		await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
		const end = await page
			.locator('main .page > :last-child')
			.evaluate((el) => el.getBoundingClientRect().bottom);
		expect(end).toBeLessThanOrEqual(dock.y);
	});

	test('what a finger presses is large enough for it', async ({ page, fleet }) => {
		const ids = await fleet.alerts();
		for (const path of [
			'/',
			'/machines/oracle-1',
			'/alerts',
			`/alerts/${ids.UnitFailed}`,
			'/logs'
		]) {
			await page.goto(path);
			await expect(page.getByRole('main')).not.toBeEmpty();
			await page.waitForTimeout(500);
			const small = await page
				.locator('nav a, nav button, header a, main button, main a:not(.link)')
				.evaluateAll((all) =>
					all
						.filter((el) => (el as HTMLElement).checkVisibility({ visibilityProperty: true }))
						.map((el) => {
							const r = el.getBoundingClientRect();
							const grown = [getComputedStyle(el, '::after'), getComputedStyle(el, '::before')]
								.filter((s) => s.position === 'absolute')
								.map((s) => parseFloat(s.height) || 0);
							return { say: el.textContent!.trim(), high: Math.max(r.height, ...grown) };
						})
						.filter((el) => el.high < 32)
				);
			expect(small).toEqual([]);
		}
	});

	test('back returns to where the last screen was left', async ({ page, fleet: _ }) => {
		await page.goto('/');
		await expect(page.locator('[data-service="oracle-1/lavalink"]')).toBeVisible();
		await page.evaluate(() => scrollTo(0, 700));
		await page.locator('[data-service="oracle-1/lavalink"]').getByRole('link').click();
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('lavalink');
		expect(await page.evaluate(() => scrollY)).toBe(0);
		await page.goBack();
		await expect(page.locator('[data-service="oracle-1/lavalink"]')).toBeVisible();
		await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(400);
	});

	test('a sheet rises over the screen and goes back down by its grip', async ({
		page,
		fleet: _
	}) => {
		await page.goto('/logs');
		await page.getByRole('button', { name: 'Unit', exact: true }).tap();
		const sheet = page.getByRole('dialog', { name: 'Units' });
		await expect(sheet).toBeVisible();
		await page.waitForTimeout(400);
		const card = await box(page, 'dialog .card');
		expect(Math.round(card.y + card.height)).toBe(844);
		await expect(sheet.getByRole('button', { name: 'Close' })).not.toBeFocused();
		await page.mouse.move(195, card.y + 10);
		await page.mouse.down();
		await page.mouse.move(195, card.y + 260, { steps: 8 });
		await page.mouse.up();
		await expect(sheet).toHaveCount(0);
	});
});

test.describe('on a desktop', () => {
	test.skip(({ browserName }) => browserName !== 'chromium', 'the desktop layout');

	test('the time stays over the screens, which scroll under it', async ({ page, fleet: _ }) => {
		await page.goto('/');
		await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
		const band = await box(page, 'section[aria-label="Time"]');
		await page.locator('main').evaluate((el) => (el.scrollTop = 600));
		expect(await box(page, 'section[aria-label="Time"]')).toEqual(band);
		// the charts of a screen stand under the timeline they share
		await page.goto('/machines/oracle-1');
		const line = await box(page, '[role=slider]');
		const chart = await page.getByRole('img', { name: 'CPU of oracle-1' }).boundingBox();
		expect(Math.abs(chart!.x - line.x)).toBeLessThan(1);
		expect(Math.abs(chart!.width - line.width)).toBeLessThan(1);
	});
});

test('anywhere is a name away', async ({ page, fleet: _ }, info) => {
	await page.goto('/');
	await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
	if (info.project.name === 'phone') await page.getByRole('button', { name: 'Go to' }).tap();
	else await page.keyboard.press('ControlOrMeta+k');
	const go = page.getByRole('combobox', { name: 'Go to' });
	await expect(go).toBeFocused();
	await go.fill('portf');
	await page
		.getByRole('option', { name: /portfolio/ })
		.first()
		.click();
	await expect(page).toHaveURL('/machines/oracle-2/services/portfolio');
	await expect(page.getByRole('dialog')).toHaveCount(0);
});
