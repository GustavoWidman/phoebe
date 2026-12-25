<!-- Going anywhere by name, and to any time by saying it. -->
<script lang="ts">
	import { Ask } from '#lib/data/ask.svelte.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { SOURCES } from '#lib/data/http.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { ago, when } from '#lib/derive/format.ts';
	import { stopAt } from '#lib/derive/moments.ts';
	import { byPresence, serviceVerdict } from '#lib/derive/status.ts';
	import { logsHref } from '#lib/logs/filter.ts';
	import { unitName } from '#lib/logs/names.ts';
	import { router } from '#lib/router.svelte.ts';
	import { LENGTHS, time, type Length } from '#lib/time/time.svelte.ts';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Icon, { type IconName } from '#lib/ui/Icon.svelte';
	import { parseLogSources } from '#lib/wire/parse.ts';
	import { TABS } from './nav.ts';
	import { find, timeIn, type Place } from './goto.ts';

	let { leave }: { leave: () => void } = $props();

	const units = new Ask(() => SOURCES, parseLogSources);
	let q = $state('');
	let picked = $state(0);
	let list: HTMLElement;
	/** what the keyboard covers of the screen */
	let covered = $state(0);

	const open = (href: string) => () => router.open(href);
	const e = encodeURIComponent;
	const places = $derived.by((): Place[] => [
		...TABS.map((t) => ({
			key: t.href,
			group: 'Screens',
			say: t.say,
			mark: t.icon,
			go: open(t.href)
		})),
		{ key: '/device', group: 'Screens', say: 'This device', mark: 'device', go: open('/device') },
		...byPresence(fleet.machines).map((m) => ({
			key: `machine ${m.name}`,
			group: 'Machines',
			say: m.name,
			note: seen.machine(m).say,
			mark: seen.machine(m).health,
			go: open(`/machines/${e(m.name)}`)
		})),
		...fleet.services.map((s) => ({
			key: `service ${s.machine}/${s.name}`,
			group: 'Services',
			say: s.name,
			note: s.machine,
			mark: serviceVerdict(s).health,
			go: open(`/machines/${e(s.machine)}/services/${e(s.name)}`)
		})),
		...history.moments.slice(0, 40).map((m, i) => ({
			key: m.key,
			group: 'What happened',
			say: m.title,
			note: when(m.from, clock.minute),
			mark: m.health,
			go: () => {
				router.open(m.href);
				time.to(stopAt(m, clock.minute));
			},
			quiet: i > 4
		})),
		...(Object.keys(LENGTHS) as Length[]).map((l) => ({
			key: `range ${l}`,
			group: 'Time',
			say: `Last ${l}`,
			mark: 'fleet' as const,
			go: () => time.over(l),
			quiet: true
		})),
		...(units.value ?? []).map((s) => ({
			key: `log ${s.machine} ${s.unit}`,
			group: 'Logs of a unit',
			say: unitName(s.unit),
			note: s.machine,
			mark: 'logs' as const,
			go: open(logsHref({ machine: [s.machine], unit: [s.unit] })),
			quiet: true
		}))
	]);
	const found = $derived.by(() => {
		const out = find(places, q);
		const words = q.trim();
		const at = timeIn(words, clock.minute);
		if (at !== null)
			out.unshift({
				key: 'moment',
				group: 'Time',
				say: `Go to ${when(at, clock.minute)}`,
				note: `${ago(clock.minute - at)} ago`,
				mark: 'fleet',
				go: () => time.to(at)
			});
		else if (words)
			out.push({
				key: 'search',
				group: 'Search',
				say: `Search the logs for “${words}”`,
				mark: 'search',
				go: open(logsHref({ q: words }))
			});
		return out;
	});

	const HEALTHS = ['ok', 'warn', 'bad', 'rest', 'unknown', 'note'];

	function pick(place: Place) {
		leave();
		place.go();
	}

	function key(e: KeyboardEvent) {
		const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
		if (by) {
			e.preventDefault();
			picked = (picked + by + found.length) % found.length;
			list.querySelectorAll('[role=option]')[picked]?.scrollIntoView({ block: 'nearest' });
		} else if (e.key === 'Enter' && found[picked]) {
			e.preventDefault();
			pick(found[picked]);
		}
	}

	$effect(() => {
		const view = window.visualViewport;
		if (!view) return;
		const measure = () => (covered = Math.max(0, innerHeight - view.height - view.offsetTop));
		view.addEventListener('resize', measure);
		return () => view.removeEventListener('resize', measure);
	});
</script>

<div class="finder">
	<label>
		<Icon name="search" size={18} />
		<!-- svelte-ignore a11y_autofocus: it was opened to be typed into -->
		<input
			type="search"
			placeholder="A machine, a service, 3:12, 2h ago…"
			aria-label="Go to"
			role="combobox"
			aria-expanded="true"
			aria-controls="found"
			aria-activedescendant="found-{picked}"
			autocomplete="off"
			autocapitalize="none"
			spellcheck="false"
			enterkeyhint="go"
			autofocus
			bind:value={q}
			oninput={() => {
				picked = 0;
				list.scrollTop = 0;
			}}
			onkeydown={key}
		/>
	</label>
	<div class="found" id="found" role="listbox" aria-label="Places" bind:this={list}>
		{#each found as place, i (place.key)}
			{#if place.group !== found[i - 1]?.group}<h3>{place.group}</h3>{/if}
			<button
				type="button"
				role="option"
				id="found-{i}"
				tabindex="-1"
				aria-selected={i === picked}
				onclick={() => pick(place)}
				onpointermove={(e) => e.pointerType === 'mouse' && (picked = i)}
			>
				{#if HEALTHS.includes(place.mark)}<Glyph is={place.mark as 'ok'} />{:else}<Icon
						name={place.mark as IconName}
						size={16}
					/>{/if}
				<span class="ell">{place.say}</span>
				<small>{place.note ?? ''}</small>
			</button>
		{/each}
		<!-- lets the last of them out from under the keyboard -->
		<div role="presentation" style:height="{covered + 12}px"></div>
	</div>
</div>

<style>
	.finder {
		display: flex;
		flex-direction: column;
		height: min(500px, 64vh);
	}
	label {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 50px;
		padding: 0 20px;
		border-bottom: 1px solid var(--rule);
		color: var(--mute);
		flex: none;
	}
	input {
		color: var(--ink);
		font-size: 16px;
	}
	/* it has the focus for as long as the finder is open */
	input:focus-visible {
		outline: 0;
	}
	.found {
		flex: 1;
		min-height: 0;
		padding: 0 8px;
		overflow: hidden auto;
		overscroll-behavior: contain;
	}
	h3 {
		padding: 12px 10px 4px;
		color: var(--mute);
		font-size: 13px;
		font-weight: 500;
	}
	button {
		display: grid;
		grid-template-columns: 16px minmax(0, 1fr) auto;
		align-items: center;
		gap: 10px;
		width: 100%;
		height: 34px;
		padding: 0 10px;
		border-radius: 8px;
		font-size: 14px;
	}
	button > :global(svg) {
		justify-self: center;
		color: var(--mute);
	}
	[aria-selected='true'] {
		background: var(--bg2);
	}
	small {
		color: var(--mute);
		font-size: 13px;
	}
	@media (max-width: 760px) {
		.finder {
			height: 100%;
		}
		label {
			height: 48px;
			padding: 0 12px;
			border: 0;
			border-radius: 12px;
			background: var(--bg2);
		}
		.found {
			margin: 0 -10px;
			padding: 0;
		}
		button {
			height: 46px;
			font-size: 16px;
		}
		small {
			font-size: 14px;
		}
		/* a finger picks what it touches, so nothing is picked before it */
		[aria-selected='true'] {
			background: none;
		}
		button:active {
			background: var(--press);
		}
	}
</style>
