/** contract/problems.json: fleets with what is wrong with them, as phoebe's commands say it */
import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { parseSnapshot } from '#lib/wire/parse.ts';
import { machineVerdict, problems, serviceVerdict } from './status.ts';

interface Case {
	name: string;
	fleet: unknown;
	machines: unknown[];
	services: unknown[];
	problems: unknown[];
}

const cases = JSON.parse(
	readFileSync(new URL('../../../../contract/problems.json', import.meta.url), 'utf8')
) as Case[];

test.each(cases)('$name: the app says what the commands say', (c) => {
	const fleet = parseSnapshot(c.fleet, 'fleet');
	expect(fleet.machines.map(machineVerdict)).toEqual(c.machines);
	expect(fleet.services.map(serviceVerdict)).toEqual(c.services);
	expect(
		problems(fleet).map(({ health, title, where, since }) => ({ health, title, where, since }))
	).toEqual(c.problems);
});
