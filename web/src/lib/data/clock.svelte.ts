/**
 * The one clock the screens read, on the fleet's time: `now` moves every second, for what is
 * told in seconds; `minute` moves when the minute does, for ages told in minutes. Neither moves
 * while the page is hidden, and both catch up as it shows. `real` is this device's own clock,
 * for how long ago something reached it.
 */
import type { Ms } from '#lib/wire/model.ts';

const MINUTE = 60_000;
/** a difference this small is the time an answer takes, not a clock that is wrong */
const NEGLIGIBLE = 5000;

let real = $state(Date.now());
let skew = $state(0);
const now = $derived(real + skew);
const minute = $derived(Math.floor(now / MINUTE) * MINUTE);

const tick = () => void (document.hidden || (real = Date.now()));
setInterval(tick, 1000);
document.addEventListener('visibilitychange', tick);

export const clock = {
	get real() {
		return real;
	},
	get now(): Ms {
		return now;
	},
	get minute(): Ms {
		return minute;
	},
	/** how far the fleet's time is ahead of this device's */
	get skew() {
		return skew;
	},
	/** the fleet says it is `at` */
	set(at: Ms) {
		const next = at - Date.now();
		if (Math.abs(next - skew) > NEGLIGIBLE) skew = Math.abs(next) > NEGLIGIBLE ? next : 0;
		tick();
	}
};
