import { expect, test } from 'vitest';
import type { Record } from './records.ts';
import { rows } from './rows.ts';

const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime();
const record = (t: number, text = 'line'): Record => ({
	id: String(t),
	line: { id: String(t), at: t, text } as Record['line'],
	more: [],
	folded: []
});
const list = [record(at(25, 9)), record(at(25, 1)), record(at(24, 23), 'a longer line')];
const kinds = (r: ReturnType<typeof rows>) => r.map((x) => x.kind);

test('a day is headed where the one after it ends', () => {
	expect(kinds(rows(list))).toEqual(['record', 'record', 'day', 'record']);
});

test('the moment stands between the lines after it and before it', () => {
	expect(kinds(rows(list, { moment: at(25, 5) }))[1]).toBe('moment');
	expect(kinds(rows(list, { moment: at(25, 12) }))[0]).toBe('moment');
	expect(kinds(rows(list, { moment: at(24, 1) })).at(-1)).toBe('moment');
	expect(rows([], { moment: at(24, 1) })).toEqual([]);
});

test('a line longer than there is room across takes two', () => {
	const tall = rows(list, { across: 6 }).flatMap((r) => (r.kind === 'record' ? [r.tall] : []));
	expect(tall).toEqual([false, false, true]);
});
