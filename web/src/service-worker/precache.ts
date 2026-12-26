/** the page every navigation gets, which names the files it loads */
export const SHELL = '/';

/**
 * The requests a build precaches its files with. Each goes past the browser's HTTP cache
 * (`reload`) to the network: that cache may hold an older build's `index.html` it still
 * counts as fresh, and a build that cached it would serve the older app for as long as it ran.
 */
export function precacheRequests(paths: string[], origin: string): Request[] {
	return paths.map((path) => new Request(new URL(path, origin), { cache: 'reload' }));
}

const isPage = (res: Response) => (res.headers.get('content-type') ?? '').startsWith('text/html');

/**
 * Whether `files`, by path, are one build that can open. Several nodes answer for the site, and
 * while a release reaches them one by one, some still have the build before: they answer with
 * its page, both for the shell and in place of a file they do not know. So the shell must load
 * files that are here, and nothing but the shell may be a page. What Cloudflare serves under
 * `/cdn-cgi/` is its own, and it may add it to the shell.
 */
export async function whole(files: Map<string, Response>): Promise<boolean> {
	const shell = files.get(SHELL);
	if (!shell) return false;
	for (const [path, res] of files) if (!res.ok || isPage(res) !== (path === SHELL)) return false;
	const loads = [
		...(await shell.clone().text()).matchAll(/(?:src|href)="(\/(?!cdn-cgi\/)[^"]+\.(?:js|css))"/g)
	];
	return loads.length > 0 && loads.every(([, path]) => files.has(path));
}
