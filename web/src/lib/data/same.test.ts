import { describe, expect, test } from 'vitest';
import { equal, patch, settleList } from './same.ts';

const name = (m: { name: string }) => m.name;

describe('what says the same thing stays the same object', () => {
	test('through nested objects and lists', () => {
		expect(equal({ a: [1, { b: null }] }, { a: [1, { b: null }] })).toBe(true);
		expect(equal({ a: [1, { b: null }] }, { a: [1, { b: 0 }] })).toBe(false);
		expect(equal({ a: 1 }, { a: 1, b: undefined })).toBe(false);
	});

	test('a list with nothing new in it is the list there was', () => {
		const prev = [{ name: 'lab', up: true }];
		expect(settleList(prev, [{ name: 'lab', up: true }], name)).toBe(prev);
	});

	test('only the item that changed is replaced', () => {
		const prev = [
			{ name: 'lab', up: true },
			{ name: 'altar', up: true }
		];
		const next = settleList(
			prev,
			[
				{ name: 'lab', up: true },
				{ name: 'altar', up: false }
			],
			name
		);
		expect(next[0]).toBe(prev[0]);
		expect(next[1]).toEqual({ name: 'altar', up: false });
	});
});

test('a change replaces the item of its name where it stands', () => {
	const prev = [
		{ name: 'lab', up: true },
		{ name: 'altar', up: true }
	];
	const next = patch(prev, [{ name: 'lab', up: false }], name);
	expect(next).toEqual([
		{ name: 'lab', up: false },
		{ name: 'altar', up: true }
	]);
	expect(next[1]).toBe(prev[1]);
	expect(patch(prev, [], name)).toBe(prev);
});
