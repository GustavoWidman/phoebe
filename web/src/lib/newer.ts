/**
 * Looks for a newer build of the app, now and every minute from here on: what the server says
 * stopped making sense to this one. A build for another contract takes over as soon as it is
 * here, which may take a few tries while a release reaches the nodes one by one.
 */
const APART = 60_000;
let looking = false;

export function lookForNewer() {
	if (looking) return;
	looking = true;
	const look = () =>
		navigator.serviceWorker
			?.getRegistration()
			.then((reg) => reg?.update())
			.catch(() => {});
	look();
	setInterval(look, APART);
}
