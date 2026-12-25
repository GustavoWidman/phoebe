/**
 * The app's screens as addresses, kept in the browser's history. A screen's choices (its range,
 * its view, a log search) live in the query, so that they survive a reload, can be sent, and
 * come back with the back button. Every screen deep-links; a path that names none becomes `/`.
 */
export type Route =
	| { screen: 'fleet' }
	| { screen: 'machine'; name: string }
	/** a service is its machine and its name, so it lives under its machine */
	| { screen: 'service'; machine: string; name: string }
	| { screen: 'alerts' }
	| { screen: 'alert'; id: string }
	| { screen: 'logs' }
	/** this device: its theme, its session and its notifications */
	| { screen: 'device' }
	/** signing in on the tailnet, outside every other screen */
	| { screen: 'signin' };

const routes: [RegExp, (...params: string[]) => Route][] = [
	[/^\/$/, () => ({ screen: 'fleet' })],
	[/^\/machines\/([^/]+)$/, (name) => ({ screen: 'machine', name })],
	[
		/^\/machines\/([^/]+)\/services\/([^/]+)$/,
		(machine, name) => ({ screen: 'service', machine, name })
	],
	[/^\/alerts$/, () => ({ screen: 'alerts' })],
	[/^\/alerts\/([^/]+)$/, (id) => ({ screen: 'alert', id })],
	[/^\/logs$/, () => ({ screen: 'logs' })],
	[/^\/device$/, () => ({ screen: 'device' })],
	[/^\/signin$/, () => ({ screen: 'signin' })]
];

export function parse(path: string): Route | null {
	path = path.replace(/(.)\/$/, '$1');
	for (const [pattern, route] of routes) {
		const m = pattern.exec(path);
		if (!m) continue;
		try {
			return route(...m.slice(1).map(decodeURIComponent));
		} catch {
			return null;
		}
	}
	return null;
}

export function href(route: Route): string {
	const e = encodeURIComponent;
	switch (route.screen) {
		case 'fleet':
			return '/';
		case 'machine':
			return `/machines/${e(route.name)}`;
		case 'service':
			return `/machines/${e(route.machine)}/services/${e(route.name)}`;
		case 'alert':
			return `/alerts/${e(route.id)}`;
		default:
			return `/${route.screen}`;
	}
}

/** an entry of the browser's history: how many of the app's own lie under it, and its scroll */
type Entry = { depth: number; top?: number };
const entry = (): Entry => {
	const state = history.state as Partial<Entry> | null;
	return { depth: state?.depth ?? 0, top: state?.top };
};

interface Nav {
	route: Route;
	path: string;
	query: URLSearchParams;
	depth: number;
	/** how it came to be: the app opened on it, a step deeper or in place of another, a step back */
	how: 'load' | 'open' | 'pop';
	/** where the page was scrolled when it was left */
	top: number;
}

function at(how: Nav['how']): Nav {
	const { depth, top = 0 } = entry();
	return {
		route: parse(location.pathname) ?? { screen: 'fleet' },
		path: location.pathname,
		query: new URLSearchParams(location.search),
		depth,
		how,
		top
	};
}

history.scrollRestoration = 'manual';
if (!parse(location.pathname)) history.replaceState({ depth: 0 } satisfies Entry, '', '/');
let nav = $state.raw(at('load'));

/** what scrolls: the page, unless the shell says otherwise */
let scroller: () => { scrollTop: number } = () => document.scrollingElement!;

const leave = () => history.replaceState({ ...entry(), top: Math.round(scroller().scrollTop) }, '');

function open(to: string, replace = false) {
	const url = new URL(to, location.href);
	if (url.pathname === location.pathname && url.search === location.search) return;
	if (!parse(url.pathname)) return;
	const { depth } = entry();
	if (replace) history.replaceState({ depth } satisfies Entry, '', url);
	else {
		leave();
		history.pushState({ depth: depth + 1 } satisfies Entry, '', url);
	}
	nav = at('open');
}

const go = (route: Route, replace = false) => open(href(route), replace);

/** changes this screen's choices where it stands; an unset one leaves the address */
function set(choices: Record<string, string | null>) {
	const query = new URLSearchParams(location.search);
	for (const [k, v] of Object.entries(choices)) {
		if (v === null || v === '') query.delete(k);
		else query.set(k, v);
	}
	const search = query.toString();
	if (search === location.search.slice(1)) return;
	history.replaceState(history.state, '', location.pathname + (search && `?${search}`));
	nav = { ...nav, query };
}

addEventListener('popstate', () => (nav = at('pop')));
addEventListener('pagehide', leave);

// A plain click on a link to one of the app's screens navigates without reloading.
addEventListener('click', (event) => {
	if (event.defaultPrevented || event.button !== 0) return;
	if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
	const a = event.target instanceof Element && event.target.closest('a[href]');
	if (!(a instanceof HTMLAnchorElement) || a.target || a.hasAttribute('download')) return;
	if (a.origin !== location.origin || !parse(a.pathname)) return;
	event.preventDefault();
	open(a.pathname + a.search, a.dataset.replace !== undefined);
});

export const router = {
	get nav() {
		return nav;
	},
	get route() {
		return nav.route;
	},
	get query() {
		return nav.query;
	},
	go,
	open,
	set,
	/** back to where the app came from, or to `to` when it opened here */
	back: (to = '/') => (nav.depth > 0 ? history.back() : open(to, true)),
	/** says what scrolls, until what it returns is called */
	scrolls(element: typeof scroller) {
		const was = scroller;
		scroller = element;
		return () => void (scroller = was);
	}
};
