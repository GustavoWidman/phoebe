/** The keyboard, everywhere: time with the brackets and digits, the log with a slash. */
import { router } from '#lib/router.svelte.ts';
import { steps, visit } from '#lib/time/steps.svelte.ts';
import { LENGTHS, time, type Length } from '#lib/time/time.svelte.ts';

export const KEYS: [string, string][] = [
	['⌘K', 'Go to a machine, a service or a time'],
	['/', 'Search the logs'],
	['[  ]', 'Earlier and later event'],
	['←  →', 'Move the moment'],
	['1 – 5', 'Time range'],
	['j  k', 'Next and previous log line'],
	['Esc', 'Close, then back to now']
];

/** the log's search is asked to take the focus once it is on screen */
let wanted = $state(false);
export const search = {
	get wanted() {
		return wanted;
	},
	taken: () => void (wanted = false)
};

export function keys(find: () => void): () => void {
	const press = (e: KeyboardEvent) => {
		if (e.defaultPrevented) return;
		if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			return find();
		}
		if (e.metaKey || e.ctrlKey || e.altKey || document.querySelector('dialog[open]')) return;
		if (router.route.screen === 'signin') return;
		const at = e.target instanceof Element ? e.target : null;
		if (at?.closest('input, textarea')) {
			if (e.key === 'Escape') (at as HTMLElement).blur();
			return;
		}
		const range = (Object.keys(LENGTHS) as Length[])[Number(e.key) - 1];
		if (e.key === '/') {
			e.preventDefault();
			wanted = true;
			if (router.route.screen !== 'logs') router.open('/logs');
		} else if (e.key === '[') visit(steps.earlier);
		else if (e.key === ']') steps.later ? visit(steps.later) : time.now();
		else if (e.key === 'Escape') time.now();
		else if (range) time.over(range);
		else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
			e.preventDefault();
			const { from, to } = time.window;
			const step = ((to - from) / 240) * (e.shiftKey ? 10 : 1);
			time.to(time.moment + (e.key === 'ArrowLeft' ? -step : step));
		}
	};
	addEventListener('keydown', press);
	return () => removeEventListener('keydown', press);
}
