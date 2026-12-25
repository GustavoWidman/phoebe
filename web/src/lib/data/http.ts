/**
 * The routes that answer on demand, as URLs, and the request behind each. Every answer is
 * checked against the contract as it arrives. A request the session no longer opens sends the
 * app to sign in.
 */
import type { Parser } from '#lib/wire/parse.ts';
import type { Ms, ServiceId } from '#lib/wire/model.ts';

const access = () => import('#lib/auth/access.ts');

/** a service as the api names it: `<machine>/<name>` */
export const servicePath = (s: { machine: string; name: string }) => `${s.machine}/${s.name}`;

/** why there is no answer: what the server said, or nothing if it said nothing */
export class Refused extends Error {
	constructor(
		readonly status: number,
		readonly reason: string
	) {
		super(reason || `the server answered ${status}`);
	}
}

export async function get<T>(url: string, parse: Parser<T>, signal?: AbortSignal): Promise<T> {
	const res = await (await access()).signed(url, { signal });
	if (res.status === 401) void (await access()).refused();
	if (!res.ok) throw new Refused(res.status, (await res.text().catch(() => '')).slice(0, 300));
	return parse(await res.json(), url);
}

export const query = (params: Record<string, string | number | null | undefined>) => {
	const q = new URLSearchParams();
	for (const [k, v] of Object.entries(params)) if (v != null && v !== '') q.set(k, String(v));
	return q.toString();
};

export const RANGES = ['1h', '6h', '24h', '7d', '30d'] as const;
export type Range = (typeof RANGES)[number];
/** a range that ends now, or a span of its own */
export type Span = Range | { from: Ms; to: Ms };

const over = (span: Span) =>
	typeof span === 'string'
		? { range: span }
		: { from: Math.round(span.from), to: Math.round(span.to) };

export const trendsUrl = (span: Span) => `/api/trends?${query(over(span))}`;
export const latencyUrl = (service: ServiceId, span: Span) =>
	`/api/latency?${query({ service: servicePath(service), ...over(span) })}`;
export const alertUrl = (id: string) => `/api/alerts/${encodeURIComponent(id)}`;
export const alertsUrl = (range: Range) => `/api/alerts?${query({ range })}`;
export const SOURCES = '/api/logs/sources';
