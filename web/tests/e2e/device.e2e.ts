import type { Page } from '@playwright/test';
import { expect, test } from './fleet.ts';
import { stubPush, type PushStub } from './push.ts';

// signed in, so the entry the device screen shows carries the session's device name
test.use({ signin: true });

/** the key the simulated fleet serves, and the one subscription in its list */
const KEY =
	'BBgqG0VbQAPnBlmSzWD_uRkfTJJ7rNkfZc3HbxlUfhd8DBhqYt_DqIxDFK71gxU01Umj-1CqpRCOP0NQP_4183g';
const LISTED = 'https://web.push.apple.com/QGxfixture-iphone';
const NEW = 'https://web.push.apple.com/QGxnew-iphone';

/** signed in, then on the device screen with the browser's push as `stub` says */
async function open(page: Page, stub: PushStub) {
	await page.addInitScript(stubPush, stub);
	await page.goto('/signin');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('Signed in');
	await page.goto('/device');
	return page.locator('[data-push]');
}

test('the device screen shows the session it reads as', async ({ page, fleet: _ }) => {
	await open(page, { permission: 'default', subscription: null, subscribe: { endpoint: NEW } });
	const session = page.locator('section', {
		has: page.getByRole('heading', { name: 'Session', exact: true })
	});
	await expect(session).toContainText('gustavo@github');
	await expect(session).toContainText('iphone');
	await expect(session).toContainText(/Until \w{3} \d+ \w{3}, .* from now/);
});

test('turning notifications on shows the entry to add to the list, and how', async ({
	page,
	fleet: _
}) => {
	const push = await open(page, {
		permission: 'default',
		subscription: null,
		subscribe: { endpoint: NEW }
	});
	await expect(push).toHaveAttribute('data-push', 'off');
	const on = push.getByRole('switch');
	await expect(on).not.toBeChecked();
	await on.click();
	await expect(push).toHaveAttribute('data-push', 'uncommitted');
	await expect(on).toBeChecked();
	await expect(push).toContainText('add this entry to the subscription list');
	const entry = JSON.parse((await push.locator('.entry pre').textContent())!);
	expect(entry).toMatchObject({ name: 'iphone', endpoint: NEW });
	expect(Object.keys(entry.keys).sort()).toEqual(['auth', 'p256dh']);
	await expect(push).toContainText('agenix -e secrets/phoebe-push-subscriptions.age');

	await on.click();
	await expect(push).toHaveAttribute('data-push', 'off');
	await expect(push.locator('.entry')).toHaveCount(0);
});

test('on a phone, the entry scrolls into view above the dock', async ({ page, fleet: _ }, info) => {
	test.skip(info.project.name !== 'phone', 'the dock is the phone frame');
	const push = await open(page, {
		permission: 'default',
		subscription: null,
		subscribe: { endpoint: NEW }
	});
	await push.getByRole('switch').click();
	const entry = push.locator('.entry');
	await entry.evaluate((el) => el.scrollIntoView({ block: 'end' }));
	const bottom = await entry.evaluate((el) => el.getBoundingClientRect().bottom);
	const dock = await page.locator('.dock').evaluate((el) => el.getBoundingClientRect().top);
	expect(bottom).toBeLessThanOrEqual(dock);
	// a long line of it scrolls in its own box, not the page
	expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
});

test('a device the list already holds is on, and turning it off names the entry to remove', async ({
	page,
	fleet: _
}) => {
	const push = await open(page, {
		permission: 'granted',
		subscription: { endpoint: LISTED, key: KEY },
		subscribe: { endpoint: NEW }
	});
	await expect(push).toHaveAttribute('data-push', 'on');
	await expect(push.getByRole('switch')).toBeChecked();
	await push.getByRole('switch').click();
	await expect(push).toContainText('The subscription list still has "iphone"');
});

test('notifications blocked in the browser say where to allow them', async ({ page, fleet: _ }) => {
	const push = await open(page, {
		permission: 'denied',
		subscription: null,
		subscribe: { endpoint: NEW }
	});
	await expect(push).toHaveAttribute('data-push', 'denied');
	await expect(push).toContainText('They are blocked for phoebe');
	await expect(push.getByRole('switch')).toHaveCount(0);
});

test("an iPhone's Safari tab is sent to the Home Screen app", async ({ page, fleet: _ }) => {
	const push = await open(page, {
		supported: false,
		ios: true,
		permission: 'default',
		subscription: null,
		subscribe: { endpoint: NEW }
	});
	await expect(push).toHaveAttribute('data-push', 'install');
	await expect(push).toContainText('Add phoebe to the Home Screen');
	await expect(push.getByRole('switch')).toHaveCount(0);
});

test('the Home Screen app on an iPhone subscribes', async ({ page, fleet: _ }) => {
	const push = await open(page, {
		ios: true,
		standalone: true,
		permission: 'default',
		subscription: null,
		subscribe: { endpoint: NEW }
	});
	await push.getByRole('switch').click();
	await expect(push).toHaveAttribute('data-push', 'uncommitted');
});
