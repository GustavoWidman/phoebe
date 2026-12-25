/** Where one can go from anywhere, and which of it one is at. */
import type { Route } from '#lib/router.svelte.ts';
import type { IconName } from '#lib/ui/Icon.svelte';

export const TABS: { href: string; say: string; icon: IconName; has: Route['screen'][] }[] = [
	{ href: '/', say: 'Fleet', icon: 'fleet', has: ['fleet', 'machine', 'service'] },
	{ href: '/logs', say: 'Logs', icon: 'logs', has: ['logs'] },
	{ href: '/alerts', say: 'Alerts', icon: 'alerts', has: ['alerts', 'alert'] }
];

/** the screen above this one, as its back button names it */
export function above(route: Route): { href: string; say: string } | null {
	switch (route.screen) {
		case 'machine':
			return { href: '/', say: 'Fleet' };
		case 'service':
			return { href: `/machines/${encodeURIComponent(route.machine)}`, say: route.machine };
		case 'alert':
			return { href: '/alerts', say: 'Alerts' };
		case 'device':
			return { href: '/', say: 'Fleet' };
		default:
			return null;
	}
}
