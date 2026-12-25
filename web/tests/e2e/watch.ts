/**
 * What a page put on screen, frame by frame, for the tests that say nothing on it flickers.
 * A state is where the app is and what its screen is headed by; one that comes back after
 * another took its place is a flash.
 */
import type { Page } from '@playwright/test';

interface Watched {
	/** each state the page was seen in, as it changed */
	states: string[];
	/** how far the page moved by itself, and what moved; Chromium alone measures it */
	shifts: { by: number; what: string }[];
}

/** watches every page this one opens, on a clock that agrees with the fleet's, as clocks do */
export async function watch(page: Page, now: number) {
	await page.addInitScript((off) => {
		const real = Date.now.bind(Date);
		Date.now = () => real() + off;
		const seen: Watched = { states: [], shifts: [] };
		(window as unknown as { seen: Watched }).seen = seen;
		const look = () => {
			const main = document.querySelector('main');
			const head = main?.querySelector('h1, h2, input')?.textContent?.trim() ?? '';
			const state = `${location.pathname} ${main?.childElementCount ? `“${head}”` : 'empty'}`;
			if (main && state !== seen.states.at(-1)) seen.states.push(state);
			requestAnimationFrame(look);
		};
		requestAnimationFrame(look);
		if (PerformanceObserver.supportedEntryTypes.includes('layout-shift'))
			new PerformanceObserver((list) => {
				for (const e of list.getEntries() as unknown as {
					value: number;
					hadRecentInput: boolean;
					sources: { node: Element | null }[];
				}[])
					// a line that is written pushes the ones before it down
					if (!e.hadRecentInput && !e.sources.every((s) => s.node?.closest?.('.line')))
						seen.shifts.push({
							by: e.value,
							what: e.sources.map(({ node }) => node?.className || node?.nodeName || '').join(', ')
						});
			}).observe({ type: 'layout-shift', buffered: true });
	}, now - Date.now());
	const read = () => page.evaluate(() => (window as unknown as { seen: Watched }).seen);
	return {
		states: async () => (await read()).states,
		/** the shifts a reader could notice */
		shifts: async () => (await read()).shifts.filter((s) => s.by > 0.002)
	};
}
