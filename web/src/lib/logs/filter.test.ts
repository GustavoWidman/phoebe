import { describe, expect, test } from 'vitest';
import { ALL, choose, cut, logsHref, marks, params, picked, read, search } from './filter.ts';

test('a filter survives its trip through the address', () => {
	const f = {
		machine: ['lab', '!altar'],
		unit: ['/var/log/coeus.log'],
		level: 'warn' as const,
		q: '"no route" -retry /5\\d\\d/',
		until: null
	};
	expect(read(new URLSearchParams(search(f)))).toEqual(f);
	expect(read(new URLSearchParams(''))).toEqual(ALL);
	expect(logsHref({})).toBe('/logs');
	expect(params({ ...ALL, until: 2000 }).to).toBe('2000');
});

test('what an address gets wrong is left out', () => {
	expect(read(new URLSearchParams('level=loud&to=2000&x=y'))).toEqual(ALL);
});

test('a name is wanted, left out or neither', () => {
	let pick = choose([], 'lab', 'in');
	expect(picked(pick, 'lab')).toBe('in');
	pick = choose(pick, 'lab', 'out');
	expect([pick, picked(pick, 'lab')]).toEqual([['!lab'], 'out']);
	expect(choose(pick, 'lab', null)).toEqual([]);
});

describe('a search is marked in the text', () => {
	const hits = (q: string, text: string) =>
		cut(text, marks(q))
			.filter((p) => p.hit)
			.map((p) => p.text);

	test('words, phrases and patterns, whatever their case', () => {
		expect(hits('refused "to host"', 'Refused by peer, refused to host')).toEqual([
			'Refused',
			'refused',
			'to host'
		]);
		expect(hits('/5\\d\\d/', 'answered 502')).toEqual(['502']);
	});

	test('but not what must not appear, and not half a pattern', () => {
		expect(hits('-peer', 'a peer')).toEqual([]);
		expect(hits('a.b', 'aXb a.b')).toEqual(['a.b']);
		expect(marks('/(/')).toBeNull();
	});

	test('and the pieces put together are the text', () => {
		const text = 'one two one';
		expect(
			cut(text, marks('one'))
				.map((p) => p.text)
				.join('')
		).toBe(text);
	});
});
