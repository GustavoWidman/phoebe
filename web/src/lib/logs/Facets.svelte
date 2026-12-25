<!--
	Which machines and units the log is of. A row is taken in with a click and left out with its
	own button; rows stay where they are whatever is picked.
-->
<script lang="ts">
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import Icon from '#lib/ui/Icon.svelte';
	import { viewport } from '#lib/ui/viewport.svelte.ts';
	import type { LogSource } from '#lib/wire/model.ts';
	import { choose, picked, type Filter, type Pick } from './filter.ts';
	import { lines, unitName } from './names.ts';

	let {
		filter,
		sources,
		change,
		only = null
	}: {
		filter: Filter;
		/** what wrote to the log; null until it is known */
		sources: readonly LogSource[] | null;
		change: (part: Partial<Filter>) => void;
		/** one of the two, where they are not shown together */
		only?: 'machine' | 'unit' | null;
	} = $props();

	const MOST = 120;
	let q = $state('');

	interface Facet {
		name: string;
		say: string;
		note: string | null;
		/** null while not known */
		lines: number | null;
	}
	const gather = (of: 'machine' | 'unit', from: readonly LogSource[]): Facet[] => {
		const by = new Map<string, Facet>();
		for (const s of from) {
			const name = s[of];
			const facet = by.get(name) ?? {
				name,
				say: of === 'unit' ? unitName(name) : name,
				note: of === 'unit' && s.service && s.service !== unitName(name) ? s.service : null,
				lines: 0
			};
			facet.lines! += s.lines;
			by.set(name, facet);
		}
		return [...by.values()].sort((a, b) => b.lines! - a.lines!);
	};
	/** the fleet's machines, whatever they wrote, and any other the log has lines of */
	const machines = $derived.by(() => {
		const wrote = new Map(gather('machine', sources ?? []).map((f) => [f.name, f]));
		const all = fleet.machines.map(({ name }): Facet => {
			const facet = wrote.get(name);
			wrote.delete(name);
			return facet ?? { name, say: name, note: null, lines: sources && 0 };
		});
		return [...all, ...wrote.values()];
	});
	const units = $derived.by(() => {
		const wanted = filter.machine.some((m) => !m.startsWith('!'));
		const from = (sources ?? []).filter((s) => {
			const how = picked(filter.machine, s.machine);
			return wanted ? how === 'in' : how !== 'out';
		});
		const facets = gather('unit', from);
		// a unit that is picked stays to be let go, even if it wrote nothing on these machines
		for (const name of filter.unit.map((u) => u.replace(/^!/, '')))
			if (!facets.some((f) => f.name === name))
				facets.push({ name, say: unitName(name), note: null, lines: 0 });
		const text = q.trim().toLowerCase();
		return facets.filter(
			(f) => !text || f.name.toLowerCase().includes(text) || f.note?.includes(text)
		);
	});

	const set = (of: 'machine' | 'unit', pick: Pick) => change({ [of]: pick });
</script>

{#snippet facet(of: 'machine' | 'unit', f: Facet)}
	{@const how = picked(filter[of], f.name)}
	<li class:out={how === 'out'}>
		<button
			class="pick"
			type="button"
			role="checkbox"
			aria-checked={how === 'in'}
			onclick={() => set(of, choose(filter[of], f.name, how === null ? 'in' : null))}
		>
			<i>
				{#if how === 'in'}<Icon name="check" size={viewport.phone ? 14 : 11} />{/if}
			</i>
			<span class="ell">{f.say}</span>
			{#if f.note}<small class="ell">{f.note}</small>{/if}
		</button>
		<span class="m">{f.lines === null ? '' : lines(f.lines)}</span>
		<button
			class="hide"
			type="button"
			aria-label={how === 'out' ? `Show ${f.say}` : `Hide ${f.say}`}
			onclick={() => set(of, choose(filter[of], f.name, how === 'out' ? null : 'out'))}
		>
			{how === 'out' ? 'Show' : 'Hide'}
		</button>
	</li>
{/snippet}

{#if only !== 'unit'}
	{#if !only}<h2>Machines</h2>{/if}
	<ul>
		{#each machines as f (f.name)}{@render facet('machine', f)}{/each}
	</ul>
{/if}
{#if only !== 'machine'}
	{#if !only}<h2>Units</h2>{/if}
	<input
		type="search"
		placeholder="Find a unit or service…"
		aria-label="Find a unit or service"
		autocomplete="off"
		autocapitalize="none"
		spellcheck="false"
		bind:value={q}
	/>
	<ul>
		{#each units.slice(0, MOST) as f (f.name)}{@render facet('unit', f)}{/each}
	</ul>
	{#if !units.length && sources}<p class="mute">No unit by that name.</p>{/if}
{/if}

<style>
	h2 {
		margin-bottom: 4px;
	}
	ul + h2 {
		margin-top: 20px;
	}
	ul {
		margin: 0 -8px;
	}
	input {
		height: 30px;
		margin: 2px 0 6px;
		padding: 0 10px;
		border: 1px solid var(--rule);
		border-radius: 8px;
		font-size: 13px;
	}
	input:focus {
		border-color: var(--acc);
		outline: 0;
	}
	li {
		position: relative;
		display: flex;
		align-items: center;
		height: 28px;
		border-radius: 8px;
		font-size: 13px;
	}
	.pick {
		display: flex;
		align-items: center;
		gap: 8px;
		flex: 1;
		min-width: 0;
		height: 100%;
		padding-left: 8px;
	}
	i {
		display: grid;
		place-items: center;
		width: 14px;
		height: 14px;
		border: 1px solid var(--rule2);
		border-radius: 4px;
		flex: none;
	}
	[aria-checked='true'] i {
		border-color: var(--ink);
		background: var(--ink);
		color: var(--bg);
	}
	small {
		flex: 1;
		color: var(--mute);
		font-size: 12px;
	}
	li > span {
		padding: 0 8px;
		color: var(--mute);
		font-size: 12px;
	}
	.hide {
		position: absolute;
		right: 0;
		height: 100%;
		padding: 0 8px;
		border-radius: 0 8px 8px 0;
		color: var(--ink2);
		font-size: 12px;
		opacity: 0;
	}
	.out .ell {
		color: var(--mute);
		text-decoration: line-through;
	}
	.out .hide {
		opacity: 1;
	}
	.out > span {
		visibility: hidden;
	}
	.hide:focus-visible {
		opacity: 1;
		background: var(--bg2);
	}
	@media (hover: hover) and (pointer: fine) {
		li:hover {
			background: var(--press);
		}
		li:hover .hide {
			opacity: 1;
		}
		li:hover > span {
			visibility: hidden;
		}
		.hide:hover {
			color: var(--ink);
			text-decoration: underline;
			text-underline-offset: 3px;
		}
	}
	@media (max-width: 760px) {
		li {
			height: 46px;
			font-size: 16px;
		}
		i {
			width: 20px;
			height: 20px;
		}
		small,
		li > span {
			font-size: 14px;
		}
		input {
			height: 44px;
			padding: 0 12px;
			border: 0;
			border-radius: 12px;
			background: var(--bg2);
			font-size: 16px;
		}
		.hide {
			position: static;
			padding: 0 12px;
			color: var(--mute);
			font-size: 14px;
			opacity: 1;
		}
	}
</style>
