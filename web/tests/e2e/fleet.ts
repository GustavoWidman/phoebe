/**
 * A `phoebe web --fixture` of the worker's own, serving the built app, and the test's way to
 * move its clock. The fixture starts firing (t = 0) and is all clear from t = 1080 on. It lets
 * anyone read the fleet, unless a test file asks for `signin`: then it asks its readers to sign
 * in, as a node does, and signs in whoever asks on its own address.
 */
import { spawn, type ChildProcess } from 'node:child_process';
import { createServer, type AddressInfo } from 'node:net';
import { resolve } from 'node:path';
import { test as base } from '@playwright/test';

export const FIRING = 0;
export const CLEAR = 1200;

type Phoebe = {
	base: string;
	/** what the fleet's clock says at the start of a test, in ms */
	now: number;
	/** moves the clock to `t` seconds into the timeline, held still unless `speed` is given; what it says then */
	seek(t: number, speed?: number): Promise<number>;
	/** the id of each alert the fixture knows, by its rule */
	alerts(): Promise<Record<string, string>>;
};

const BINARY = process.env.PHOEBE ?? resolve(import.meta.dirname, '../../../target/release/phoebe');
const BUILD = process.env.PHOEBE_WEB ?? resolve(import.meta.dirname, '../../build');

/** a port nobody listens on, so that the phone's tests and the desktop's can run side by side */
const free = () =>
	new Promise<number>((ok) => {
		const s = createServer().listen(0, '127.0.0.1', () => {
			const { port } = s.address() as AddressInfo;
			s.close(() => ok(port));
		});
	});

export const test = base.extend<{ fleet: Phoebe }, { phoebe: Phoebe; signin: boolean }>({
	signin: [false, { scope: 'worker', option: true }],
	phoebe: [
		async ({ signin }, use) => {
			const port = await free();
			const base = `http://127.0.0.1:${port}`;
			const args = ['web', '--fixture', '--speed', '0', '--listen', `127.0.0.1:${port}`];
			const server: ChildProcess = spawn(
				BINARY,
				[...args, '--web-dir', BUILD, ...(signin ? ['--signin'] : [])],
				{ stdio: 'ignore' }
			);
			for (let i = 0; ; i++) {
				try {
					if ((await fetch(`${base}/api/hello`)).ok) break;
				} catch {}
				if (i > 100) throw new Error(`${BINARY} did not start`);
				await new Promise((ok) => setTimeout(ok, 100));
			}
			await use({
				base,
				now: 0,
				async seek(t, speed = 0) {
					const res = await fetch(`${base}/fixture/seek?t=${t}&speed=${speed}`, { method: 'POST' });
					if (!res.ok) throw new Error(`seek: ${res.status}`);
					return ((await res.json()) as { now: number }).now;
				},
				async alerts() {
					const all = (await (await fetch(`${base}/api/alerts?range=7d`)).json()) as {
						id: string;
						rule: string;
					}[];
					// newest first, so the last of a rule to be told is its newest
					return Object.fromEntries(all.reverse().map((a) => [a.rule, a.id]));
				}
			});
			server.kill();
		},
		{ scope: 'worker' }
	],
	fleet: async ({ phoebe }, use) => {
		await use({ ...phoebe, now: await phoebe.seek(FIRING) });
	},
	baseURL: async ({ phoebe }, use) => use(phoebe.base)
});

export { expect } from '@playwright/test';
