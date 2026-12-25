import { expect, test } from 'vitest';
import { strip } from './blocks.ts';

test('each block is drawn where its time is, the one still filling up as far as it goes', () => {
	const step_ms = 60_000;
	const values = Array(95).fill(1);
	values[0] = null;
	values[1] = null;
	values[4] = 0;
	values[94] = 0;
	const drawn = strip({ from: step_ms, step_ms }, values);
	expect(drawn.unknown).toBe('M0 47h16.4V53h-16.4Z');
	expect(drawn.warn).toBe('M40 8h16.4V92h-16.4Z');
	expect(drawn.ok.startsWith('M20 26h16.4')).toBe(true);
	expect(drawn.bad).toBe('M940 0h10.0V100h-10.0Z');
});
