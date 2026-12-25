/**
 * Lines as the reader thinks of them. A line that carries on the one its unit wrote before it
 * belongs to that line's record, so a stack trace is one thing. Records of one minute that
 * differ only in their numbers fold into one, which says how many it stands for.
 */
import type { LogLine } from '#lib/wire/model.ts';

export interface Record {
	/** the id of its first line, which names the record wherever it is shown */
	id: string;
	line: LogLine;
	/** what carries it on, in the order it was written */
	more: LogLine[];
	/** the later records it stands for, newest first */
	folded: Record[];
}

/** a unit writes the lines of one record at once; one that comes later starts its own */
const TOGETHER = 2000;

const from = (l: LogLine) => `${l.machine}\n${l.unit}`;

/** `lines`, newest first, as records, newest first */
export function records(lines: readonly LogLine[]): Record[] {
	const out: Record[] = [];
	/** by unit, the carrying lines whose first line has not come up yet, newest first */
	const waiting = new Map<string, LogLine[]>();
	for (const line of lines) {
		const unit = from(line);
		const more = waiting.get(unit);
		if (line.more) {
			if (more) more.push(line);
			else waiting.set(unit, [line]);
			continue;
		}
		if (more && more[0].at - line.at <= TOGETHER) {
			waiting.delete(unit);
			out.push({ id: line.id, line, more: more.reverse(), folded: [] });
		} else out.push({ id: line.id, line, more: [], folded: [] });
	}
	// lines whose beginning is not among these stand on their own until it is
	for (const lost of waiting.values()) {
		const line = lost.pop()!;
		out.push({ id: line.id, line, more: lost.reverse(), folded: [] });
	}
	if (waiting.size) out.sort((a, b) => b.line.at - a.line.at);
	return out;
}

/** a message without its numbers, ids and times: what two repeats have in common */
export const shape = (text: string) =>
	text
		.slice(0, 240)
		.replace(/\b[0-9a-f]{8}-[0-9a-f-]{27}\b/gi, '#')
		.replace(/\b(?=[a-z]*\d)[0-9a-z]{6,}\b/gi, '#')
		.replace(/\d+(?:[.:,]\d+)*/g, '#');

const shapes = new WeakMap<LogLine, string>();
/** a line's shape, worked out once: the list is folded again with every line that arrives */
function shapeOf(line: LogLine): string {
	let s = shapes.get(line);
	if (s === undefined) shapes.set(line, (s = shape(line.text)));
	return s;
}

const MINUTE = 60_000;

/**
 * `records` with the ones that repeat within a minute folded into the first of them, which
 * stays where it is while its count grows, so that a busy log does not move under the reader.
 */
export function fold(records: readonly Record[]): Record[] {
	const out: (Record | null)[] = [];
	/** by kind and minute: where on `out` the earliest seen so far is, and the later ones */
	const seen = new Map<string, { at: number; later: Record[] }>();
	for (const r of records) {
		// a record of several lines is worth reading each time
		if (r.more.length) {
			out.push(r);
			continue;
		}
		const { at, level } = r.line;
		const kind = `${Math.floor(at / MINUTE)}\n${from(r.line)}\n${level}\n${shapeOf(r.line)}`;
		const was = seen.get(kind);
		if (was) {
			was.later.push(out[was.at]!);
			out[was.at] = null;
			was.at = out.length;
		} else seen.set(kind, { at: out.length, later: [] });
		out.push(r);
	}
	for (const { at, later } of seen.values())
		if (later.length) out[at] = { ...out[at]!, folded: later };
	return out.filter((r) => r !== null);
}
