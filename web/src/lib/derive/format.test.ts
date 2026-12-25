import { describe, expect, test } from 'vitest';
import {
	DAY,
	HOUR,
	MINUTE,
	ago,
	dayName,
	dur,
	latency,
	load,
	pct,
	rate,
	say,
	sentence,
	size,
	span,
	when
} from './format.ts';

// moments around noon, which fall on the same day in every time zone a test runs in
const at = (iso: string) => Date.parse(iso);
const now = at('2026-11-25T12:00:00Z');

test('a day is named the way one speaks of it', () => {
	expect(dayName(now - HOUR, now)).toBe('Today');
	expect(dayName(now - DAY, now)).toBe('Yesterday');
	expect(dayName(at('2026-11-22T12:00:00Z'), now)).toBe('Sun 22 Nov');
});

test('a moment carries its day only when it is another one', () => {
	expect(when(now - MINUTE, now)).toMatch(/^\d\d:\d\d$/);
	expect(when(now - DAY, now)).toMatch(/^yesterday \d\d:\d\d$/);
	expect(span(now - HOUR, now, now)).toMatch(/^\d\d:\d\d – \d\d:\d\d$/);
	expect(span(now - 3 * DAY, now - 3 * DAY + HOUR, now)).toMatch(/^22 Nov \d\d:\d\d – \d\d:\d\d$/);
});

test('a duration has two units at most, and none that is zero', () => {
	expect(
		[20_000, 43 * MINUTE, 2 * HOUR, 2 * HOUR + 13 * MINUTE, 23 * DAY + 4 * HOUR, 2 * DAY].map(dur)
	).toEqual(['<1m', '43m', '2h', '2h 13m', '23d 4h', '2d']);
	expect([0, 5 * MINUTE, 26 * HOUR, 12 * DAY].map(ago)).toEqual(['now', '5m', '26h', '12d']);
});

describe('a quantity stays three digits wide', () => {
	test.each([
		[pct(0.047), '5%'],
		[pct(null), '–'],
		[latency(3.21), '3.2 ms'],
		[latency(241.4), '241 ms'],
		[latency(9.97), '10 ms'],
		[latency(1500), '1.5 s'],
		[rate(812), '812 B/s'],
		[rate(999_700), '1.0 MB/s'],
		[rate(25_400), '25 kB/s'],
		[size(24 * 2 ** 30), '24 GiB'],
		[size(1.9 * 2 ** 40), '1.9 TiB'],
		[load(0.4), '0.40'],
		[load(30.12), '30.1']
	])('%j reads %s', (quantity, words) => expect(say(quantity)).toBe(words));
});

test('a sentence keeps the spelling of the identifier it starts with', () => {
	expect(sentence('lavalink.service failed on oracle-1')).toBe(
		'lavalink.service failed on oracle-1.'
	);
	expect(sentence('the certificate expires in 8d')).toBe('The certificate expires in 8d.');
});
