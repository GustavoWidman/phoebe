/**
 * Looks for a newer build of the app, once in a while at most: what the server says stopped
 * making sense to this one. A build for another contract takes over as soon as it is here.
 */
const APART = 60_000;
let last = 0;

export function lookForNewer() {
	if (Date.now() - last < APART) return;
	last = Date.now();
	navigator.serviceWorker
		?.getRegistration()
		.then((reg) => reg?.update())
		.catch(() => {});
}
