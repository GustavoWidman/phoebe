/**
 * Takes the readme's pictures, in light and in dark: the fleet on a desktop, three screens of
 * a phone, and the card a link to the repository unfolds to. They show `phoebe web --fixture`,
 * never a real fleet, with its clock held, so the same app gives the same pictures.
 *
 *   bun scripts/pictures.ts [--phoebe <binary>]     (after `bun run build`; writes ../docs)
 */
import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { chromium, webkit, type BrowserContextOptions, type Page } from '@playwright/test';

const WEB = resolve(import.meta.dirname, '..');
const DOCS = resolve(WEB, '../docs');
const i = process.argv.indexOf('--phoebe');
const PHOEBE = i < 0 ? resolve(WEB, '../target/release/phoebe') : resolve(process.argv[i + 1]!);
const PORT = 7993;
const BASE = `http://127.0.0.1:${PORT}`;
const PLACE = {
	timezoneId: 'America/Sao_Paulo',
	locale: 'en-US',
	serviceWorkers: 'block'
} as const;

const DESKTOP: BrowserContextOptions = {
	...PLACE,
	viewport: { width: 1240, height: 860 },
	deviceScaleFactor: 2
};
const PHONE: BrowserContextOptions = {
	...PLACE,
	viewport: { width: 390, height: 780 },
	deviceScaleFactor: 3,
	isMobile: true,
	hasTouch: true
};

const server = spawn(
	PHOEBE,
	[
		'web',
		'--fixture',
		'--speed',
		'0',
		'--listen',
		`127.0.0.1:${PORT}`,
		'--web-dir',
		join(WEB, 'build')
	],
	{ stdio: 'ignore' }
);
process.on('exit', () => server.kill());
for (let tries = 0; ; tries++) {
	try {
		if ((await fetch(`${BASE}/api/hello`)).ok) break;
	} catch {}
	if (tries > 100) throw new Error(`${PHOEBE} did not start`);
	await new Promise((ok) => setTimeout(ok, 100));
}
const alerts = (await (await fetch(`${BASE}/api/alerts?range=30d`)).json()) as {
	id: string;
	rule: string;
}[];
const failed = alerts.find((alert) => alert.rule === 'UnitFailed')!;

const browsers = { desktop: await chromium.launch(), phone: await webkit.launch() };

/** what the screen at `path` looks like once it is still, after `act` on it */
async function shoot(
	device: keyof typeof browsers,
	colorScheme: 'light' | 'dark',
	path: string,
	act?: (page: Page) => Promise<unknown>
) {
	const context = await browsers[device].newContext({
		...(device === 'desktop' ? DESKTOP : PHONE),
		colorScheme,
		reducedMotion: 'reduce'
	});
	const page = await context.newPage();
	const settle = async () => {
		await page.waitForFunction(
			() => document.querySelector('main')?.childElementCount && document.fonts.status === 'loaded'
		);
		await page.waitForTimeout(700);
	};
	await page.goto(`${BASE}${path}`);
	await settle();
	if (act) {
		await act(page);
		await settle();
	}
	const png = await page.screenshot();
	await context.close();
	return png;
}

/** taps the timeline this far along it */
const at = (part: number) => async (page: Page) => {
	const box = (await page.getByRole('slider', { name: 'Moment shown' }).boundingBox())!;
	await page.touchscreen.tap(box.x + box.width * part, box.y + box.height / 2);
};

const data = (type: string, bytes: Buffer) => `data:${type};base64,${bytes.toString('base64')}`;

/** lays `html` out on a page `width` wide and photographs it, `height` high or as high as it is */
async function render(html: string, width: number, deviceScaleFactor: number, height?: number) {
	const page = await browsers.desktop.newPage({
		viewport: { width, height: height ?? 100 },
		deviceScaleFactor
	});
	await page.setContent(html);
	await page.evaluate(async () => {
		await Promise.all([...document.images].map((image) => image.decode()));
		await document.fonts.ready;
	});
	const png = await page.screenshot({ fullPage: !height, omitBackground: true });
	await page.close();
	return png;
}

/** the screens beside each other, their corners round, as `docs/<name>.webp` */
async function save(name: string, screens: Buffer[], width: number, radius: number, line: string) {
	const gap = 28;
	const style = `width:${width}px;box-sizing:border-box;border:1px solid ${line};border-radius:${radius}px`;
	const png = await render(
		`<body style="margin:0;background:none;display:flex;align-items:start;gap:${gap}px">` +
			screens.map((screen) => `<img style="${style}" src="${data('image/png', screen)}">`).join(''),
		screens.length * width + (screens.length - 1) * gap,
		1.5
	);
	const page = await browsers.desktop.newPage();
	const webp = await page.evaluate(
		async (src) => {
			const image = new Image();
			image.src = src;
			await image.decode();
			const canvas = document.createElement('canvas');
			canvas.width = image.width;
			canvas.height = image.height;
			canvas.getContext('2d')!.drawImage(image, 0, 0);
			return canvas.toDataURL('image/webp', 0.92).split(',')[1]!;
		},
		data('image/png', png)
	);
	await page.close();
	writeFileSync(join(DOCS, `${name}.webp`), Buffer.from(webp, 'base64'));
	console.log(`docs/${name}.webp`);
}

/** the picture a link to the repository unfolds to, which GitHub takes as a png of this size */
async function card(fleet: Buffer) {
	const font = (name: string) =>
		`@font-face{font-family:sans;font-weight:400 700;src:url(${data(
			'font/woff2',
			readFileSync(join(WEB, 'node_modules/@fontsource-variable/instrument-sans/files', name))
		)})}`;
	const crescent = data('image/svg+xml', readFileSync(join(WEB, 'static/favicon-dark.svg')));
	const png = await render(
		`<style>${font('instrument-sans-latin-wght-normal.woff2')}
			body{margin:0;width:1280px;height:640px;overflow:hidden;background:#0b0b0c;color:#f6f6f3;font-family:sans;position:relative}
			header{position:absolute;left:56px;top:64px;display:flex;align-items:center;gap:28px}
			header img{width:104px} b{font-size:76px;letter-spacing:-.03em} p{margin:0;position:absolute;left:72px;top:196px;font-size:34px;color:#a5a5a0}
			.shot{position:absolute;left:72px;top:288px;width:1136px;border:1px solid #fff3;border-radius:14px}
		</style>
		<header><img src="${crescent}"><b>phoebe</b></header>
		<p>a lamp for a nix fleet, so i can see what's on fire.</p>
		<img class="shot" src="${data('image/png', fleet)}">`,
		1280,
		1,
		640
	);
	writeFileSync(join(DOCS, 'social.png'), png);
	console.log('docs/social.png');
}

mkdirSync(DOCS, { recursive: true });
await Promise.all(
	(['light', 'dark'] as const).map(async (scheme) => {
		const line = scheme === 'light' ? '#0002' : '#fff3';
		const [fleet, ...phone] = await Promise.all([
			shoot('desktop', scheme, '/'),
			shoot('phone', scheme, '/'),
			shoot('phone', scheme, `/alerts/${failed.id}`),
			shoot('phone', scheme, '/logs', at(0.6))
		]);
		await save(`fleet-${scheme}`, [fleet], 1240, 12, line);
		if (scheme === 'dark') await card(fleet);
		await save(`phone-${scheme}`, phone, 390, 28, line);
	})
);
await Promise.all(Object.values(browsers).map((browser) => browser.close()));
server.kill();
