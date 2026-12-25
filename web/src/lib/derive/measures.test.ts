import { expect, test } from 'vitest';
import { healthOf } from './measures.ts';

const of = (cores: number) => ({
	hardware: { arch: 'x86_64', cores, mem_bytes: 0, disk_bytes: 0 }
});

test('a disk is worth a look before it pages, and a busy cpu never is', () => {
	expect([0.5, 0.86, 0.9, null].map((v) => healthOf('disk', v, null))).toEqual([
		'ok',
		'warn',
		'bad',
		'unknown'
	]);
	expect(healthOf('cpu', 1, null)).toBe('ok');
});

test('a load counts against the cores that share it', () => {
	expect([healthOf('load', 30, of(16)), healthOf('load', 30, of(32))]).toEqual(['warn', 'ok']);
});
