/**
 * The log as rows to draw: its records, a heading where a day ends, and the moment the reader
 * is at, between the lines written after it and before it.
 */
import { dayKey } from '#lib/derive/format.ts';
import type { Ms } from '#lib/wire/model.ts';
import type { Record } from './records.ts';

export type Row =
	| { kind: 'record'; id: string; record: Record; tall: boolean }
	| { kind: 'day'; id: string; at: Ms }
	| { kind: 'moment'; id: string; at: Ms };

export function rows(
	records: readonly Record[],
	{ moment = null, across = Infinity }: { moment?: Ms | null; across?: number } = {}
): Row[] {
	const out: Row[] = [];
	let day: string | null = null;
	let placed = moment === null;
	const place = () => {
		out.push({ kind: 'moment', id: 'moment', at: moment! });
		placed = true;
	};
	for (const record of records) {
		const { at, text } = record.line;
		if (!placed && at <= moment!) place();
		const on = dayKey(at);
		if (day !== null && day !== on) out.push({ kind: 'day', id: on, at });
		day = on;
		out.push({ kind: 'record', id: record.id, record, tall: text.length > across });
	}
	if (!placed && out.length) place();
	return out;
}
