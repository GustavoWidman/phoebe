import { CLEAR, expect, test } from './fleet.ts';

test('while things are wrong, the fleet counts them and lists the gravest first', async ({
	page,
	fleet
}) => {
	const ids = await fleet.alerts();
	await page.goto('/');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things are wrong');
	const wrong = page.getByRole('main').getByRole('listitem').getByRole('link');
	await expect(wrong.nth(0)).toHaveAccessibleName(
		/^not working lavalink\.service failed oracle-1 \d+m$/
	);
	await expect(wrong.nth(0)).toHaveAttribute('href', `/alerts/${ids.UnitFailed}`);
	await expect(wrong.nth(1)).toHaveAccessibleName(/^worth a look lab cannot reach portfolio/);
	await expect(wrong.nth(2)).toHaveAttribute('href', `/alerts/${ids.CertExpiring}`);
	await expect(page).toHaveTitle('(2) phoebe');
	await expect(page.getByRole('navigation', { name: 'Main' })).toContainText('Alerts');
});

test('each machine shows its dials, and one that rests is not one that failed', async ({
	page,
	fleet: _
}) => {
	await page.goto('/');
	const oracle = page.locator('[data-machine="oracle-1"]');
	await expect(oracle).toHaveAttribute('data-kind', 'up');
	for (const dial of ['CPU', 'Memory', 'Disk'])
		await expect(oracle.getByRole('img', { name: new RegExp(`^${dial} \\d+%$`) })).toBeVisible();
	await expect(oracle).toContainText('Up 23d');
	await expect(page.getByRole('link', { name: /laptop-mac Resting for 2h/ })).toBeVisible();
});

test('the machines show as dials, tracks or a table, as the reader left them', async ({
	page,
	fleet: _
}) => {
	await page.goto('/');
	const as = page.getByRole('radiogroup', { name: 'Show machines as' });
	await as.getByRole('radio', { name: 'Table' }).click();
	await expect(page.getByRole('main').getByRole('table')).toContainText('laptop-mac');
	await as.getByRole('radio', { name: 'Tracks' }).click();
	await page
		.getByRole('radiogroup', { name: 'Measure' })
		.getByRole('radio', { name: 'Disk' })
		.click();
	await expect(page.getByRole('img', { name: 'Disk of oracle-1' })).toBeVisible();
	await page.reload();
	await expect(as.getByRole('radio', { name: 'Tracks' })).toBeChecked();
	await expect(page.getByRole('img', { name: 'Disk of oracle-1' })).toBeVisible();
});

test('a service one node cannot reach is worth a look, and one name on two machines is two services', async ({
	page,
	fleet: _
}) => {
	await page.goto('/');
	await expect(page.locator('[data-service="oracle-2/portfolio"]')).toHaveAttribute(
		'data-health',
		'warn'
	);
	const derp = page.locator('[data-service$="/derp"]');
	await expect(derp).toHaveCount(2);
	await derp.nth(1).getByRole('link').click();
	await expect(page).toHaveURL('/machines/oracle-2/services/derp');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('derp');
	await page.goto('/services/derp');
	await expect(page).toHaveURL('/');
});

test('what ends while the fleet is open leaves by itself', async ({ page, fleet }) => {
	await page.goto('/');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things are wrong');
	await fleet.seek(CLEAR);
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('Everything is up', {
		timeout: 20_000
	});
	await expect(page.getByText('5 machines and 19 services')).toBeVisible();
	await expect(page).toHaveTitle('phoebe');
	await expect(page.locator('[data-machine="laptop-mac"]')).toHaveAttribute('data-kind', 'up');
});
