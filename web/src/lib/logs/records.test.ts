import { describe, expect, test } from 'vitest';
import type { LogLine } from '#lib/wire/model.ts';
import { fold, records } from './records.ts';

let n = 0;
const line = (text: string, on: Partial<Record<keyof LogLine, unknown>> = {}) =>
	({
		id: `${n++}`,
		at: 1_000_000 - n,
		machine: 'lab',
		unit: 'app.service',
		level: 'info',
		text,
		...on
	}) as LogLine;

describe('a stack trace is one record', () => {
	test('with its lines in the order they were written', () => {
		const [record] = records([
			line('  at b', { more: true }),
			line('  at a', { more: true }),
			line('it broke', { level: 'error' })
		]);
		expect(record.line.text).toBe('it broke');
		expect(record.more.map((l) => l.text)).toEqual(['  at a', '  at b']);
	});

	test('even when another unit wrote in between', () => {
		const got = records([
			line('  at a', { more: true }),
			line('hello', { unit: 'other.service' }),
			line('it broke')
		]);
		expect(got.map((r) => [r.line.text, r.more.length])).toEqual([
			['hello', 0],
			['it broke', 1]
		]);
	});

	test('and stands alone while its first line is on the next page', () => {
		const got = records([line('  at b', { more: true }), line('  at a', { more: true })]);
		expect(got).toHaveLength(1);
		expect(got[0].line.text).toBe('  at a');
		expect(got[0].more.map((l) => l.text)).toEqual(['  at b']);
	});
});

describe('repeats fold', () => {
	const beat = (ms: number, on = {}) => line(`heartbeat ack in ${ms}ms`, on);

	test('within a minute, into the first of them, whatever came between', () => {
		const got = fold(records([beat(41), line('done'), beat(39), beat(44), line('start')]));
		expect(got.map((r) => [r.line.text, r.folded.map((f) => f.line.text)])).toEqual([
			['done', []],
			['heartbeat ack in 44ms', ['heartbeat ack in 41ms', 'heartbeat ack in 39ms']],
			['start', []]
		]);
	});

	test('so a new one only adds to the count of the row it joins', () => {
		const old = [beat(39), line('done'), beat(44)];
		const rows = (lines: LogLine[]) => fold(records(lines)).map((r) => r.id);
		expect(rows([beat(41), ...old])).toEqual(rows(old));
	});

	test('but not across minutes, units or levels', () => {
		const lines = [
			beat(1, { at: 7 * 60_000 }),
			beat(2, { at: 6 * 60_000 }),
			beat(3, { at: 6 * 60_000, unit: 'x' }),
			beat(4, { at: 6 * 60_000, level: 'warn' })
		];
		expect(fold(records(lines))).toHaveLength(4);
	});
});
