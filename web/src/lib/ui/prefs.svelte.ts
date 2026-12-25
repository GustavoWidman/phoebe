/** What the reader last chose on this device: which view, which measure, whether repeats fold. */

/** a choice of `among`, kept under `name`; anything else that was kept counts as never chosen */
export function pref<T extends string>(name: string, among: readonly T[], first: T) {
	const key = `phoebe-${name}`;
	const kept = (() => {
		try {
			return localStorage.getItem(key) as T | null;
		} catch {
			return null;
		}
	})();
	let value = $state<T>(kept && among.includes(kept) ? kept : first);
	return {
		get value() {
			return value;
		},
		set value(next: T) {
			value = next;
			try {
				localStorage.setItem(key, next);
			} catch {}
		}
	};
}
