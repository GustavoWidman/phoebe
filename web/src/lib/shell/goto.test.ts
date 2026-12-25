import { expect, test } from 'vitest';
import { find, timeIn, type Place } from './goto.ts';

const place = (group: string, say: string, more: Partial<Place> = {}): Place => ({
	key: `${group} ${say}`,
	group,
	say,
	mark: 'ok',
	go: () => {},
	...more
});
const places = [
	place('Screens', 'Fleet'),
	place('Machines', 'lab', { note: 'Up 39d' }),
	place('Services', 'nfs', { note: 'lab' }),
	place('Services', 'labeler', { note: 'altar' }),
	place('Logs', 'nfs-server', { note: 'lab', quiet: true })
];
const says = (q: string) => find(places, q).map((p) => p.say);

test('without a search, every place but the many', () => {
	expect(says(' ')).toEqual(['Fleet', 'lab', 'nfs', 'labeler']);
});

test('the group with the closest name leads, and a note counts as text', () => {
	expect(says('lab')).toEqual(['lab', 'labeler', 'nfs', 'nfs-server']);
	expect(says('nfs lab')).toEqual(['nfs', 'nfs-server']);
	expect(says('zebra')).toEqual([]);
});

test('a time is the last one of its name', () => {
	const now = new Date(2026, 11, 25, 16, 4).getTime(); // a Friday
	const at = (q: string) => {
		const t = timeIn(q, now);
		return t === null ? null : new Date(t).toString().slice(0, 21);
	};
	expect(at('3:12')).toBe('Fri Dec 25 2026 03:12');
	expect(at('17:00')).toBe('Thu Dec 24 2026 17:00');
	expect(at('yesterday 9:00')).toBe('Thu Dec 24 2026 09:00');
	expect(at('tuesday 9:00')).toBe('Tue Dec 22 2026 09:00');
	expect(at('fri 18:00')).toBe('Fri Dec 18 2026 18:00');
	expect(at('40m')).toBe('Fri Dec 25 2026 15:24');
	expect(at('2h ago')).toBe('Fri Dec 25 2026 14:04');
	for (const q of ['', '25:00', '3:61', 'nfs', '12']) expect(at(q)).toBeNull();
});
