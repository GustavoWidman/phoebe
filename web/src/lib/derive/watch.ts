/**
 * What no alert says and may become wrong: a disk near its limit, a machine short of something, a
 * certificate about to run out, a service that drops checks. An entry stays until its reading is
 * well clear of the limit, so that one hovering there does not come and go. The gravest lead.
 */
import type { Alert, Machine, Ms, Service, ServiceTrend, Vitals } from '#lib/wire/model.ts';
import { DAY, HOUR, count } from './format.ts';
import type { Grid } from './grid.ts';
import { cores, healthOf, measure } from './measures.ts';
import { alertTitle, hostOf, isFiring } from './status.ts';

export interface Watch {
	key: string;
	health: 'bad' | 'warn';
	say: string;
	href: string;
}

/** this far under a limit a reading is clear of it */
const CLEAR = 0.97;
const CERT = 21 * DAY;
const LOOK_BACK = 6 * HOUR;

export function watch(
	seen: {
		machines: readonly Machine[];
		services: readonly Service[];
		alerts: readonly Alert[];
		vitals: (machine: string) => Vitals | null;
		trends: Grid | null;
		trend: (s: Service) => ServiceTrend | null;
		now: Ms;
	},
	was: ReadonlySet<string> = new Set()
): Watch[] {
	const out: Watch[] = [];
	const firing = seen.alerts.filter(isFiring);
	for (const m of seen.machines) {
		const v = m.state.kind === 'up' ? seen.vitals(m.name) : null;
		if (!v) continue;
		const href = `/machines/${encodeURIComponent(m.name)}`;
		const over = (name: 'disk' | 'mem' | 'load' | 'temp', say: (value: number) => string) => {
			const { read, limits } = measure(name);
			const value = read(v);
			const key = `${name} ${m.name}`;
			if (value === null || !limits) return;
			if (name === 'disk' && firing.some((a) => a.machine === m.name && a.rule.startsWith('Disk')))
				return;
			if (value >= limits(m)[0] * (was.has(key) ? CLEAR : 1))
				out.push({
					key,
					health: healthOf(name, value, m) === 'bad' ? 'bad' : 'warn',
					say: say(value),
					href
				});
		};
		over('disk', (d) => `${m.name} disk is ${Math.round(d * 100)}% full`);
		over('mem', (d) => `${m.name} memory is ${Math.round(d * 100)}% full`);
		over('load', (d) => `${m.name} load is ${Math.round(d)} on ${count(cores(m), 'core')}`);
		over('temp', (d) => `${m.name} is at ${Math.round(d)}°`);
	}
	const certs = new Set<string>();
	for (const s of seen.services) {
		const href = `/machines/${encodeURIComponent(s.machine)}/services/${encodeURIComponent(s.name)}`;
		for (const p of s.probes) {
			if (p.cert_expires_at === null || p.cert_expires_at - seen.now > CERT) continue;
			const host = hostOf(p.target);
			if (certs.has(host)) continue;
			certs.add(host);
			if (firing.some((a) => alertTitle(a).includes(host))) continue;
			const left = Math.max(0, Math.floor((p.cert_expires_at - seen.now) / DAY));
			out.push({
				key: `cert ${host}`,
				health: 'warn',
				say: `${host} certificate has ${count(left, 'day')}`,
				href
			});
		}
		const trend = seen.trend(s);
		if (!trend || !seen.trends || !s.probes.length) continue;
		const steps = Math.min(trend.up.length, Math.round(LOOK_BACK / seen.trends.step_ms));
		const part = trend.up.slice(-steps).filter((v) => v !== null);
		if (!part.length) continue;
		const failed = 1 - part.reduce((sum, v) => sum + v, 0) / part.length;
		const key = `checks ${s.machine}/${s.name}`;
		if (failed >= (was.has(key) ? 0.01 : 0.02))
			out.push({
				key,
				health: 'warn',
				say: `${s.name} failed ${Math.round(failed * 100)}% of checks in 6h`,
				href
			});
	}
	return out.sort((a, b) => Number(b.health === 'bad') - Number(a.health === 'bad'));
}
