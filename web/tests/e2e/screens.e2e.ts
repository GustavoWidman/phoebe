import { CLEAR, expect, test } from './fleet.ts';

test('a machine shows its measures over the window, its units and its log', async ({
	page,
	fleet: _
}) => {
	await page.goto('/machines/oracle-1');
	const main = page.getByRole('main');
	await expect(main.getByRole('heading', { level: 1 })).toHaveText('oracle-1');
	for (const lane of ['CPU', 'Memory', 'Disk', 'Load', 'Swap', 'In, Out', 'Read, Write'])
		await expect(main.getByRole('img', { name: `${lane} of oracle-1`, exact: true })).toBeVisible();
	await expect(main).toContainText('213 active, 1 failed');
	await expect(main.getByRole('button', { name: /heartbeat acknowledged/ }).first()).toBeVisible();
	await main.getByRole('link', { name: 'Open in logs' }).click();
	await expect(page).toHaveURL('/logs?machine=oracle-1');
});

test('a machine that rests says since when, and keeps what it measured', async ({
	page,
	fleet: _
}) => {
	await page.goto('/machines/laptop-mac');
	await expect(page.getByRole('main')).toContainText('Resting for 2h');
	await expect(page.getByRole('img', { name: 'CPU of laptop-mac' })).toBeVisible();
});

test('a service shows how long it takes from every node, and who cannot reach it', async ({
	page,
	fleet: _
}) => {
	await page.goto('/machines/oracle-2/services/portfolio');
	const main = page.getByRole('main');
	await expect(main).toContainText(/lab cannot reach it for \d+m/);
	for (const node of ['altar', 'lab', 'oracle-1', 'oracle-2'])
		await expect(main.getByRole('img', { name: `Latency from ${node}` })).toBeVisible();
	await expect(main).toContainText('no answer');
	await expect(main).toContainText('blog.r3dlust.com');
});

test('a service that only sends a heartbeat has a history of it', async ({ page, fleet }) => {
	const at = Math.round(fleet.now / 1000) - 4 * 3600;
	await page.goto(`/machines/oracle-1/services/norn?at=${at}`);
	const main = page.getByRole('main');
	await expect(main).toContainText('Heartbeat on time100%');
	await expect(main).not.toContainText('Not measured');
});

test('a job on a timer waits for its next run, and is not down between two', async ({
	page,
	fleet
}) => {
	const path = '/machines/oracle-1/services/logrotate';
	await page.goto(path);
	const main = page.getByRole('main');
	await expect(main).toContainText('Waiting for its next run');
	await expect(main).toContainText('Job healthy100%');
	await expect(main).toContainText(/Timer active\s*Last run 15:00/);
	await page.goto(`${path}?at=${Math.round(fleet.now / 1000) - 4 * 3600}`);
	await expect(main).toContainText('Job healthy100%');
	await expect(main).not.toContainText('of the time not healthy');
});

test('a notification opens the alert, how it went and the log around it', async ({
	page,
	fleet
}) => {
	const ids = await fleet.alerts();
	await page.goto(`/alerts/${ids.UnitFailed}`);
	const main = page.getByRole('main');
	await expect(main.getByRole('heading', { level: 1 })).toHaveText('lavalink.service failed');
	await expect(main).toContainText(/Firing for \d+m, since 14:59/);
	await expect(main).toContainText('Fires on oracle-1, then the 3 other nodes');
	await expect(main).toContainText('Notification sent by');
	await expect(
		main.getByRole('button', { name: /error java\.lang\.OutOfMemoryError/ }).first()
	).toBeVisible();
	// the fingerprint alone, which a notification carries, opens its latest firing
	await page.goto(`/alerts/${ids.UnitFailed.split('-')[0]}`);
	await expect(main.getByRole('heading', { level: 1 })).toHaveText('lavalink.service failed');
});

test('an alert that ends while it is open says so', async ({ page, fleet }) => {
	const ids = await fleet.alerts();
	await page.goto(`/alerts/${ids.UnitFailed}`);
	const main = page.getByRole('main');
	await expect(main).toContainText('Firing for');
	await fleet.seek(CLEAR);
	await expect(main).not.toContainText('Firing for', { timeout: 20_000 });
	await expect(main).toContainText('Resolved on all 4 nodes');
});

test('the alerts of a month are listed by day, and lead to each firing', async ({
	page,
	fleet
}) => {
	const ids = await fleet.alerts();
	await page.goto('/alerts');
	const main = page.getByRole('main');
	await expect(main.getByRole('heading', { level: 1 })).toContainText('firing');
	await expect(main.getByRole('heading', { level: 2, name: 'Last 30 days' })).toBeVisible();
	await main.getByRole('link', { name: 'The volume / is almost full' }).click();
	await expect(page).toHaveURL(new RegExp(`/alerts/${ids.DiskAlmostFull}`));
	await expect(main).toContainText('2h 13m');
});

test('an alert nobody knows, a machine and a service, say so', async ({ page, fleet: _ }) => {
	for (const [path, name] of [
		['/alerts/0123456789abcdef', 'alert'],
		['/machines/nothing', 'nothing'],
		['/machines/lab/services/nothing', 'nothing']
	]) {
		await page.goto(path);
		await expect(page.getByRole('heading', { level: 1 })).toContainText(name);
	}
});

test('an alert nobody answers about is not said to be gone', async ({ page, fleet: _ }) => {
	await page.route('**/api/alerts/*', (r) => r.fulfill({ status: 503, body: '' }));
	await page.goto('/alerts/0123456789abcdef');
	const title = page.getByRole('main').getByRole('heading', { level: 1 });
	await expect(title).toHaveText('No answer about this alert');
	await page.unroute('**/api/alerts/*');
	await expect(title).toHaveText('This alert is not kept any more', { timeout: 20_000 });
});

test('the device screen holds the theme', async ({ page, fleet: _ }) => {
	await page.goto('/device');
	const theme = page.getByRole('radiogroup', { name: 'Theme' });
	await theme.getByRole('radio', { name: 'Dark' }).click();
	await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
	await page.reload();
	await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
	await theme.getByRole('radio', { name: 'System' }).click();
	await expect(page.locator('html')).not.toHaveAttribute('data-theme', /./);
});
