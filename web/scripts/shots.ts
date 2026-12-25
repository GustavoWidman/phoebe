/**
 * Photographs every screen and state of the built app against `phoebe web --fixture`, on a
 * phone (webkit, 390 by 844) and a desktop (chromium, 1440 by 900), light and dark, with the
 * fixture's clock moved to each state. Then lays each set out as a contact sheet.
 *
 *   bun scripts/shots.ts [--phoebe <binary>] [--out <dir>] [--only <state>]
 *
 * It starts its own servers with the build in build/, one open to anyone and one that asks its
 * readers to sign in, for the sign-in and device states, holds their clocks still, and takes a
 * few shots at once. Shots land in shots/<state>-<phone|desk>-<light|dark>.png, sheets in
 * shots/sheet-<phone|desk>-<light|dark>.png.
 */
import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import {
	chromium,
	webkit,
	type BrowserContext,
	type BrowserContextOptions,
	type Page
} from '@playwright/test';
import { stubPush, type PushStub } from '../tests/e2e/push.ts';

const WEB = resolve(import.meta.dirname, '..');
const args = process.argv.slice(2);
const flag = (name: string) => {
	const i = args.indexOf(`--${name}`);
	return i < 0 ? undefined : args[i + 1];
};
const PHOEBE = flag('phoebe') ?? resolve(WEB, '../target/release/phoebe');
const OUT = resolve(flag('out') ?? join(WEB, 'shots'));
const ONLY = flag('only');
const PORT = 7991;
const BASE = `http://127.0.0.1:${PORT}`;
/** the fixture that asks its readers to sign in */
const SIGNIN = `http://127.0.0.1:${PORT + 1}`;

/** the fixture's clock: the timeline starts firing; from 18 minutes on it is all clear */
const FIRING = 0;
const CLEAR = 1200;

type Device = 'phone' | 'desk';
type State = {
	name: string;
	t: number;
	path: (alerts: Record<string, string>) => string;
	on?: Device[];
	/** on the fixture that signs its readers in, the page first set up by `before` */
	signin?: boolean;
	before?: (page: Page) => Promise<unknown>;
	act?: (page: Page) => Promise<unknown>;
};

const NEW = 'https://web.push.apple.com/QGxnew-iphone';
const KEY =
	'BBgqG0VbQAPnBlmSzWD_uRkfTJJ7rNkfZc3HbxlUfhd8DBhqYt_DqIxDFK71gxU01Umj-1CqpRCOP0NQP_4183g';
const push = (stub: PushStub) => (page: Page) => page.addInitScript(stubPush, stub);
const offTailnet = (page: Page) => page.route('**/auth/ping', (r) => r.abort('connectionrefused'));
/** the device's session, marked as one the server no longer takes */
const ended = (page: Page) =>
	page.evaluate(async () => {
		const db = await new Promise<IDBDatabase>((ok) => {
			const r = indexedDB.open('phoebe-device', 1);
			r.onsuccess = () => ok(r.result);
		});
		const store = (mode: IDBTransactionMode) =>
			db.transaction('phoebe-device', mode).objectStore('phoebe-device');
		const stored = await new Promise<{ session: object }>((ok) => {
			const r = store('readonly').get('this');
			r.onsuccess = () => ok(r.result);
		});
		stored.session = { ...stored.session, ended: true };
		await new Promise((ok) => (store('readwrite').put(stored, 'this').onsuccess = ok));
	});

/** presses the timeline this far along it */
const at = (part: number) => async (page: Page) => {
	const box = (await page.getByRole('slider', { name: 'Moment shown' }).boundingBox())!;
	await page.mouse.click(box.x + box.width * part, box.y + box.height / 2);
};
const radio = (name: string) => (page: Page) =>
	page.getByRole('radio', { name, exact: true }).first().click();

const PORTFOLIO = '/machines/oracle-2/services/portfolio';
const STATES: State[] = [
	{ name: 'fleet', t: FIRING, path: () => '/' },
	{ name: 'fleet-past', t: FIRING, path: () => '/', act: at(0.86) },
	{ name: 'fleet-tracks', t: FIRING, path: () => '/', act: radio('Tracks') },
	{ name: 'fleet-table', t: FIRING, path: () => '/', act: radio('Table') },
	{ name: 'fleet-clear', t: CLEAR, path: () => '/' },
	{ name: 'machine', t: FIRING, path: () => '/machines/oracle-1' },
	{ name: 'machine-resting', t: FIRING, path: () => '/machines/laptop-mac' },
	{ name: 'service', t: FIRING, path: () => PORTFOLIO },
	{ name: 'service-clear', t: CLEAR, path: () => PORTFOLIO },
	{ name: 'alerts', t: FIRING, path: () => '/alerts' },
	{ name: 'alerts-clear', t: CLEAR, path: () => '/alerts' },
	{ name: 'alert-page', t: FIRING, path: (a) => `/alerts/${a.UnitFailed}` },
	{ name: 'alert-info', t: FIRING, path: (a) => `/alerts/${a.CertExpiring}` },
	{ name: 'alert-resolved', t: FIRING, path: (a) => `/alerts/${a.DiskAlmostFull}` },
	{ name: 'logs', t: FIRING, path: () => '/logs' },
	{ name: 'logs-past', t: FIRING, path: () => '/logs', act: at(0.6) },
	{ name: 'logs-search', t: FIRING, path: () => '/logs?q=lavalink&level=warn' },
	{ name: 'logs-none', t: FIRING, path: () => '/logs?q=/(/' },
	{
		name: 'logs-line',
		t: FIRING,
		path: () => '/logs?q=unreachable',
		act: (page) => page.locator('[data-id]').first().click()
	},
	{
		name: 'logs-units',
		t: FIRING,
		path: () => '/logs',
		on: ['phone'],
		act: (page) => page.getByRole('button', { name: 'Unit', exact: true }).click()
	},
	{
		name: 'finder',
		t: FIRING,
		path: () => '/',
		act: async (page) => {
			await page.getByRole('button', { name: /^Go to/ }).click();
			await page.getByRole('combobox').fill('or');
		}
	},
	{ name: 'device', t: FIRING, path: () => '/device' },
	{ name: 'signed-in', t: FIRING, path: () => '/signin', signin: true },
	{ name: 'signin-asking', t: FIRING, path: () => '/signin', signin: true, before: offTailnet },
	{
		name: 'signin-refused',
		t: FIRING,
		path: () => '/signin',
		signin: true,
		before: (page) =>
			page.route('**/auth/session', (r) =>
				r.fulfill({ status: 403, body: 'the tailnet policy grants no access' })
			)
	},
	{
		name: 'signin-ended',
		t: FIRING,
		path: () => '/signin',
		signin: true,
		before: async (page) => {
			await page.goto(`${SIGNIN}/device`);
			await page.getByRole('heading', { name: 'Session', exact: true }).waitFor();
			await ended(page);
			await offTailnet(page);
		}
	},
	{
		name: 'device-off',
		t: FIRING,
		path: () => '/device',
		signin: true,
		before: push({ permission: 'default', subscription: null, subscribe: { endpoint: NEW } })
	},
	{
		name: 'device-uncommitted',
		t: FIRING,
		path: () => '/device',
		signin: true,
		before: push({ permission: 'default', subscription: null, subscribe: { endpoint: NEW } }),
		act: async (page) => {
			await page.locator('[data-push]').getByRole('switch').click();
			await page.waitForSelector('.entry');
		}
	},
	{
		name: 'device-on',
		t: FIRING,
		path: () => '/device',
		signin: true,
		before: push({
			permission: 'granted',
			subscription: { endpoint: 'https://web.push.apple.com/QGxfixture-iphone', key: KEY },
			subscribe: { endpoint: NEW }
		})
	},
	{
		name: 'device-install',
		t: FIRING,
		path: () => '/device',
		signin: true,
		on: ['phone'],
		before: push({
			supported: false,
			ios: true,
			permission: 'default',
			subscription: null,
			subscribe: { endpoint: NEW }
		})
	}
];

/** waits for the screen, all it asked for and the fonts */
async function settle(page: Page) {
	await page.waitForFunction(
		() => document.querySelector('main')?.childElementCount && document.fonts.status === 'loaded'
	);
	await page.waitForTimeout(700);
}

async function seek(t: number) {
	for (const base of [BASE, SIGNIN]) {
		const res = await fetch(`${base}/fixture/seek?t=${t}&speed=0`, { method: 'POST' });
		if (!res.ok) throw new Error(`seek: ${res.status}`);
	}
}

/** the id of each alert of the snapshot, by its rule */
async function alertIds(): Promise<Record<string, string>> {
	const res = await fetch(`${BASE}/api/alerts?range=30d`);
	const alerts = (await res.json()) as { id: string; rule: string }[];
	return Object.fromEntries(alerts.reverse().map((a) => [a.rule, a.id]));
}

const servers = [
	[BASE, []],
	[SIGNIN, ['--signin']]
].map(([base, extra]) =>
	spawn(
		PHOEBE,
		[
			'web',
			'--fixture',
			'--speed',
			'0',
			'--listen',
			(base as string).replace('http://', ''),
			'--web-dir',
			join(WEB, 'build'),
			...extra
		],
		{ stdio: 'ignore' }
	)
);
process.on('exit', () => servers.forEach((s) => s.kill()));
for (const base of [BASE, SIGNIN])
	for (let i = 0; ; i++) {
		try {
			await fetch(`${base}/api/hello`);
			break;
		} catch {
			if (i > 50) throw new Error(`${PHOEBE} did not start`);
			await new Promise((ok) => setTimeout(ok, 100));
		}
	}

/** a page signed in to the fixture that asks for it */
async function signedIn(context: BrowserContext) {
	const page = await context.newPage();
	await page.goto(`${SIGNIN}/signin`);
	await page.getByRole('heading', { name: 'Signed in' }).waitFor();
	await page.close();
}

mkdirSync(OUT, { recursive: true });
const browsers = { phone: await webkit.launch(), desk: await chromium.launch() };
const SIZES: Record<Device, BrowserContextOptions> = {
	phone: {
		viewport: { width: 390, height: 844 },
		deviceScaleFactor: 2,
		isMobile: true,
		hasTouch: true
	},
	desk: { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }
};

type Shot = { state: State; device: Device; scheme: 'light' | 'dark'; file: string };
const shots: Shot[] = STATES.filter((s) => !ONLY || s.name === ONLY).flatMap((state) =>
	(state.on ?? (['phone', 'desk'] as Device[])).flatMap((device) =>
		(['light', 'dark'] as const).map((scheme) => ({
			state,
			device,
			scheme,
			file: join(OUT, `${state.name}-${device}-${scheme}.png`)
		}))
	)
);

/** a browser of its own for each, so that what one chose does not show on another */
async function shoot({ state, device, scheme, file }: Shot, alerts: Record<string, string>) {
	const context = await browsers[device].newContext({
		...SIZES[device],
		colorScheme: scheme,
		reducedMotion: 'reduce',
		timezoneId: 'America/Sao_Paulo',
		locale: 'en-US',
		serviceWorkers: 'block'
	});
	if (state.signin) await signedIn(context);
	const page = await context.newPage();
	await state.before?.(page);
	await page.goto(`${state.signin ? SIGNIN : BASE}${state.path(alerts)}`);
	await settle(page);
	if (state.name.startsWith('signin-')) await page.waitForTimeout(1500);
	if (state.act) {
		await state.act(page);
		await settle(page);
	}
	await page.screenshot({ path: file });
	console.log(file);
	await context.close();
}

// the clock is one for all, so the shots of one time are taken together, a few at once
const AT_ONCE = 4;
for (const t of new Set(shots.map((s) => s.state.t))) {
	await seek(t);
	const alerts = await alertIds();
	const left = shots.filter((s) => s.state.t === t);
	const work = async () => {
		for (let shot; (shot = left.shift());) await shoot(shot, alerts);
	};
	await Promise.all(Array.from({ length: AT_ONCE }, work));
}

if (!ONLY) {
	// contact sheets: every state of one device and theme, side by side, labeled
	const page = await browsers.desk.newPage({ deviceScaleFactor: 1 });
	for (const key of ['phone-light', 'phone-dark', 'desk-light', 'desk-dark']) {
		const files = shots.map((s) => s.file).filter((f) => f.endsWith(`-${key}.png`));
		const phone = key.startsWith('phone');
		const cols = phone ? 7 : 4;
		const w = phone ? 390 : 720;
		const cells = files
			.map((f) => {
				const name = f.split('/').pop()!.replace(`-${key}.png`, '');
				const data = readFileSync(f).toString('base64');
				return `<figure><img src="data:image/png;base64,${data}"><figcaption>${name}</figcaption></figure>`;
			})
			.join('');
		await page.setViewportSize({ width: cols * (w + 16) + 16, height: 800 });
		await page.setContent(
			`<style>body{margin:0;padding:16px;background:#8a8a85;font:500 15px/1 ui-monospace,monospace;color:#fff;display:grid;grid-template-columns:repeat(${cols},${w}px);gap:16px}figure{margin:0}img{width:${w}px;display:block}figcaption{padding-top:8px}</style>${cells}`
		);
		const file = join(OUT, `sheet-${key}.png`);
		await page.screenshot({ path: file, fullPage: true });
		console.log(file);
	}
}
await Promise.all(Object.values(browsers).map((b) => b.close()));
servers.forEach((s) => s.kill());
