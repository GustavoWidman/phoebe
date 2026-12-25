import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
	ParseError,
	parseAlertDetail,
	parseAlerts,
	parseHello,
	parseLatency,
	parseLogContext,
	parseLogEvent,
	parseLogPage,
	parseLogSources,
	parseLogVolume,
	parsePushView,
	parseStreamEvent,
	parseTrends,
	type Parser
} from './parse.ts';

/** an example of every message the server sends, generated from its types */
const contract = JSON.parse(
	readFileSync(resolve(import.meta.dirname, '../../../../contract/web.json'), 'utf8')
) as Record<string, unknown>;

/** `message` as the server sends it, which leaves out what it does not know */
const sent = (message: unknown): unknown =>
	JSON.parse(JSON.stringify(message, (_, v) => v ?? undefined));

describe('every message of contract/web.json parses', () => {
	test.each<[string, (text: string) => unknown]>([
		['stream', parseStreamEvent],
		['tail', parseLogEvent]
	])('%s', (name, parse) => {
		for (const m of contract[name] as unknown[])
			expect(sent(parse(JSON.stringify(m)))).toEqual(sent(m));
	});

	test.each<[string, Parser<unknown>]>([
		['hello', parseHello],
		['push', parsePushView],
		['trends', parseTrends],
		['latency', parseLatency],
		['logs', parseLogPage],
		['log_context', parseLogContext],
		['log_volume', parseLogVolume],
		['log_sources', parseLogSources],
		['alerts', parseAlerts],
		['alert', parseAlertDetail]
	])('%s', (name, parse) => {
		expect(sent(parse(contract[name], name))).toEqual(sent(contract[name]));
	});
});

const fleet = () =>
	structuredClone(
		(contract.stream as { kind: string }[]).find((m) => m.kind === 'fleet')!
	) as unknown as { machines: { state: { kind: string } }[]; later?: string };

test('a message off the contract names where it went wrong', () => {
	const bad = fleet();
	bad.machines[0].state.kind = 'asleep';
	expect(() => parseStreamEvent(JSON.stringify(bad))).toThrow(
		new ParseError('stream.machines[0].state.kind: not up or down or resting')
	);
});

test('what a later server adds is no reason to refuse a message', () => {
	expect(() => parseStreamEvent(JSON.stringify({ ...fleet(), later: 'yes' }))).not.toThrow();
});
