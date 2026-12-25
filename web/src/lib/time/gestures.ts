/**
 * How the pointer works a time axis. On the timeline a drag moves the playhead; on a chart a
 * mouse marks out a span to zoom to, and a finger moves the playhead, since a finger has no
 * other way to read a value. Two fingers zoom. Shift swaps the mouse's two drags.
 */
import type { Attachment } from 'svelte/attachments';
import { time } from './time.svelte.ts';

/** how far a pointer moves before it is a drag */
const SLOP = { mouse: 3, touch: 6 };
/** how high above the axis a finger slides for finer steps, and how fine */
const FINE: [px: number, by: number][] = [
	[150, 0.06],
	[60, 0.25]
];

export const works =
	(primary: 'scrub' | 'mark'): Attachment<HTMLElement> =>
	(node) => {
		const down = new Map<number, number>();
		let mode: 'wait' | 'scrub' | 'mark' | 'pinch' | null = null;
		let startX = 0;
		let startY = 0;
		let lastX = 0;
		let at = 0;
		let pinch: [number, number] = [0, 0];

		const box = () => node.getBoundingClientRect();
		const timeOf = (x: number, width: number) => {
			const { from, to } = time.shown;
			return from + (x / width) * (to - from);
		};

		const start = (e: PointerEvent) => {
			if (e.button) return;
			const { left, width } = box();
			const x = e.clientX - left;
			down.set(e.pointerId, x);
			if (down.size === 2) {
				const [a, b] = [...down.values()];
				pinch = [timeOf(a, width), timeOf(b, width)];
				mode = 'pinch';
				return;
			}
			startX = lastX = x;
			startY = e.clientY;
			at = timeOf(x, width);
			mode = 'wait';
			if (e.pointerType === 'mouse') e.preventDefault();
		};

		const move = (e: PointerEvent) => {
			const { left, width } = box();
			const x = e.clientX - left;
			const mouse = e.pointerType === 'mouse';
			if (!mode) {
				if (mouse) time.hover = timeOf(Math.max(0, Math.min(width, x)), width);
				return;
			}
			down.set(e.pointerId, x);
			if (mode === 'pinch') {
				const [a, b] = [...down.values()];
				if (Math.abs(a - b) < 24 || (b - a) * (pinch[1] - pinch[0]) <= 0) return;
				const perPx = (pinch[1] - pinch[0]) / (b - a);
				const from = pinch[0] - a * perPx;
				time.span(from, from + perPx * width, false);
				return;
			}
			if (mode === 'wait') {
				if (Math.abs(x - startX) < (mouse ? SLOP.mouse : SLOP.touch)) return;
				mode = mouse && (primary === 'mark') !== e.shiftKey ? 'mark' : 'scrub';
				node.setPointerCapture(e.pointerId);
				time.held = true;
				time.hover = null;
			}
			if (mode === 'mark') {
				const [a, b] = [startX, Math.max(0, Math.min(width, x))].sort((p, q) => p - q);
				time.marked = { from: timeOf(a, width), to: timeOf(b, width) };
				return;
			}
			const up = mouse ? 0 : startY - e.clientY;
			const by = FINE.find(([px]) => up > px)?.[1] ?? 1;
			const { from, to } = time.shown;
			at = by === 1 ? timeOf(x, width) : at + ((x - lastX) / width) * (to - from) * by;
			lastX = x;
			time.drag(at);
		};

		const end = (e: PointerEvent) => {
			if (!down.delete(e.pointerId)) return;
			const was = mode;
			if (was === 'pinch' && down.size) return;
			mode = null;
			time.held = false;
			const { left, width } = box();
			if (was === 'mark') {
				const marked = time.marked;
				time.marked = null;
				if (e.type === 'pointerup' && marked) time.span(marked.from, marked.to);
			} else if (was === 'wait' && e.type === 'pointerup') {
				const x = e.clientX - left;
				if (time.window.live && width - x < 6) time.now();
				else time.to(timeOf(x, width));
			}
		};

		const leave = () => (time.hover = null);
		const home = () => time.over('24h');

		const wheel = (e: WheelEvent) => {
			const zoom = e.ctrlKey || e.metaKey;
			if (!zoom && Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
			e.preventDefault();
			const { left, width } = box();
			if (zoom) time.zoom(Math.exp(e.deltaY * 0.004), timeOf(e.clientX - left, width));
			else {
				const { from, to } = time.window;
				time.pan((e.deltaX / width) * (to - from));
			}
		};

		const on = {
			pointerdown: start,
			pointermove: move,
			pointerup: end,
			pointercancel: end,
			pointerleave: leave,
			dblclick: home
		};
		for (const [name, act] of Object.entries(on)) node.addEventListener(name, act as EventListener);
		node.addEventListener('wheel', wheel, { passive: false });
		return () => {
			for (const [name, act] of Object.entries(on))
				node.removeEventListener(name, act as EventListener);
			node.removeEventListener('wheel', wheel);
		};
	};
