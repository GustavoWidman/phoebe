import { expect, test } from './fleet.ts';

test.use({ serviceWorkers: 'allow' });

test('the app shell opens without the network', async ({ page, context, fleet: _ }, info) => {
	test.skip(info.project.name !== 'desktop', 'Playwright drives service workers in Chromium');
	await page.goto('/');
	await page.evaluate(() => navigator.serviceWorker.ready);
	await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
	await context.setOffline(true);
	await page.reload();
	// the fleet as it was last seen, under a clock that says nobody answers
	await expect(page.locator('[data-machine="oracle-1"]')).toBeVisible();
	await expect(page.getByRole('region', { name: 'Time' })).toContainText('No answer for', {
		timeout: 20_000
	});
	await context.setOffline(false);
	await expect(page.getByRole('region', { name: 'Time' })).toContainText('Now', {
		timeout: 20_000
	});
});
