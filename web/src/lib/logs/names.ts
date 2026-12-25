/** Units as they are said: without the suffix nearly all of them share. */
export const unitName = (unit: string) => unit.replace(/\.service$/, '') || unit;

/** 1240 → 1.2k, 365000 → 365k: how many lines, where the order of it is what matters */
export function lines(n: number): string {
	if (n < 1000) return String(n);
	if (n < 9950) return `${(n / 1000).toFixed(1)}k`;
	return n < 999_500 ? `${Math.round(n / 1000)}k` : `${(n / 1e6).toFixed(1)}M`;
}
