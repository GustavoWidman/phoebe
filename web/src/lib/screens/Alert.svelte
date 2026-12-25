<!--
	One alert, where a notification lands: what it is about, how things stood around it, who saw
	it and who was told. It opens on the time the alert was firing.
-->
<script lang="ts">
	import { onDestroy, onMount, untrack } from 'svelte';
	import Bar from '#lib/alerts/Bar.svelte';
	import Checks from '#lib/charts/Checks.svelte';
	import MachineLane from '#lib/charts/MachineLane.svelte';
	import Track from '#lib/charts/Track.svelte';
	import { Ask } from '#lib/data/ask.svelte.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { history } from '#lib/data/history.svelte.ts';
	import { alertUrl, servicePath } from '#lib/data/http.ts';
	import { seen } from '#lib/data/seen.svelte.ts';
	import { HOUR, MINUTE, dur, hms, say, sameDay, when } from '#lib/derive/format.ts';
	import { incidents } from '#lib/derive/incidents.ts';
	import { measure, type LaneName, type MeasureName } from '#lib/derive/measures.ts';
	import { alertTitle, endOf, gravity, isFiring } from '#lib/derive/status.ts';
	import { events } from '#lib/derive/timeline.ts';
	import Peek from '#lib/logs/Peek.svelte';
	import { router } from '#lib/router.svelte.ts';
	import Axis from '#lib/time/Axis.svelte';
	import { LENGTHS, time } from '#lib/time/time.svelte.ts';
	import Facts from '#lib/ui/Facts.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import Title from '#lib/ui/Title.svelte';
	import { parseAlertDetail } from '#lib/wire/parse.ts';
	import type { Alert } from '#lib/wire/model.ts';

	let { id }: { id: string } = $props();

	const detail = new Ask(() => alertUrl(id), parseAlertDetail, { every: () => 30_000 });
	/** a notification names the alert alone, which is its latest firing */
	const same = (a: Alert, of: string) => a.id.split('-')[0] === of.split('-')[0];
	const alert = $derived(
		(id.includes('-') ? fleet.alertBy.get(id) : fleet.alerts.find((a) => same(a, id))) ??
			detail.value?.alert ??
			null
	);
	const firing = $derived(!!alert && isFiring(alert));
	const health = $derived(alert ? gravity(alert) : 'warn');
	// its end is part of its story, and worth asking for at once
	let fired = false;
	$effect(() => {
		if (fired && !firing) detail.again();
		fired = firing;
	});
	const machine = $derived(alert?.machine ? fleet.machineBy.get(alert.machine) : undefined);
	const service = $derived(
		alert?.service ? fleet.serviceBy.get(servicePath(alert.service)) : undefined
	);
	const story = $derived(
		events(detail.value?.timeline ?? [], fleet.nodes.length || alert?.seen_by.length || 0)
	);
	const others = $derived.by(() => {
		const all = incidents(history.alerts, clock.minute);
		const of = all.find((i) => [i.lead, ...i.rest].some((a) => a.id === alert?.id));
		if (!of || !alert) return [];
		// a service checked in two places fires twice, and says the same both times
		const said = new Set([alertTitle(alert)]);
		return [of.lead, ...of.rest].filter((a) => {
			const title = alertTitle(a);
			return a.id !== alert.id && !said.has(title) && said.add(title);
		});
	});
	const again = $derived(
		history.alerts.filter((a) => alert && same(a, alert.id) && a.id !== alert.id)
	);
	const LISTED = 6;
	/** the measure the alert is about, or what a machine in trouble shows first */
	const lanes = $derived<(LaneName & MeasureName)[]>(
		alert && /disk/i.test(alert.rule) ? ['disk'] : ['cpu', 'mem']
	);
	const checks = $derived(
		service ? history.service(service)?.up : machine ? history.machine(machine.name)?.up : null
	);

	/** the window around the alert, and the moment in it, once; the app may open right there */
	let shown = false;
	function show(a: Alert) {
		shown = true;
		const smooth = router.nav.how !== 'load';
		if (isFiring(a)) {
			const needs = (clock.now - a.starts_at) * 1.1;
			const enough = Object.entries(LENGTHS).find(([, ms]) => ms >= Math.max(needs, HOUR));
			time.now();
			time.over((enough?.[0] ?? '30d') as keyof typeof LENGTHS, smooth);
			return;
		}
		const to = endOf(a, clock.now);
		const lasted = to - a.starts_at;
		const room = Math.max(20 * MINUTE, lasted * 0.75);
		time.span(a.starts_at - room, to + room, false);
		time.to(a.starts_at + Math.min(lasted / 2, 12 * MINUTE), smooth);
	}
	let back = () => {};
	onMount(() => (back = time.keep()));
	$effect(() => {
		const a = alert;
		if (a && !shown) untrack(() => show(a));
	});
	// the way back is to the time one came from; anywhere else keeps the moment
	onDestroy(() => {
		if (router.nav.how === 'pop') back();
	});

	const TOLD = new Set(['alertname', 'severity', 'machine', 'service', 'instance', 'job']);
	const labels = $derived(
		Object.entries(alert?.labels ?? {}).filter(([k, v]) => v && !TOLD.has(k))
	);
	const e = encodeURIComponent;
	/** the day is said above; it is worth saying again where it is another */
	const stamp = (at: number) =>
		sameDay(at, alert?.starts_at ?? at) ? hms(at) : when(at, clock.minute);
</script>

{#if alert}
	{@const until = endOf(alert, clock.minute)}
	<div class="page" data-alert={alert.id}>
		<Title health={firing ? health : 'ok'} title={alertTitle(alert)}>
			{#if firing}Firing for {dur(clock.minute - alert.starts_at)}, since {when(
					alert.starts_at,
					clock.minute
				)}{:else}Over. It lasted {dur(until - alert.starts_at)}, until {when(
					until,
					clock.minute
				)}{/if}
		</Title>

		<div class="columns">
			<div>
				<Track short>
					{#snippet name()}Firing{/snippet}
					<Bar lead={[[alert.starts_at, until]]} {health} />
				</Track>
				{#if checks || ((service || machine) && !history.measured)}
					<Track short>
						{#snippet name()}{service
								? `Checks of ${service.name}`
								: `${alert.machine} answers`}{/snippet}
						<Axis>
							<div class="checks"><Checks grid={history.trends} values={checks ?? null} /></div>
						</Axis>
					</Track>
				{/if}
				{#if machine}
					{@const vitals = seen.vitals(machine.name)}
					{#each lanes as lane (lane)}
						<Track>
							{#snippet name()}
								{measure(lane).label} of {machine.name}
								<b class="m">{say(measure(lane).write(vitals && measure(lane).read(vitals)))}</b>
							{/snippet}
							<MachineLane {machine} name={lane} />
						</Track>
					{/each}
				{/if}

				<section class="story">
					<div class="bar"><h2>How it went</h2></div>
					<ol>
						{#each story as event, i (i)}
							<li>
								<time class="m">{stamp(event.at)}</time>
								<Glyph is={event.health ?? 'note'} size={10} />
								<span>{event.text}</span>
							</li>
						{/each}
					</ol>
					{#if detail.failed}<p class="mute">{detail.failed}</p>{/if}
				</section>
				{#if service?.unit}
					<Peek of={{ machine: [service.machine], unit: [service.unit.name] }} />
				{:else if alert.machine}
					<Peek of={{ machine: [alert.machine] }} />
				{/if}
			</div>
			<aside>
				<section>
					<h2>About</h2>
					{#if alert.summary}<p class="summary">{alert.summary}</p>{/if}
					<Facts
						of={[
							alert.machine && ['Machine', alert.machine, `/machines/${e(alert.machine)}`],
							alert.service && [
								'Service',
								alert.service.name,
								`/machines/${e(alert.service.machine)}/services/${e(alert.service.name)}`
							],
							['Rule', alert.rule],
							['Severity', alert.severity === 'page' ? 'pages you' : 'only shown here'],
							['Seen by', alert.seen_by.join(', ')],
							...labels.map(([k, v]) => [k, v] as const)
						]}
					/>
				</section>
				{#if others.length}
					<section>
						<h2>With it</h2>
						{#each others as a (a.id)}
							<a class="other" href="/alerts/{a.id}" data-replace>
								<Glyph is={gravity(a)} size={10} />
								<span class="ell">{alertTitle(a)}</span>
							</a>
						{/each}
					</section>
				{/if}
				{#if again.length}
					<section>
						<h2>{again.length === 1 ? 'Once more' : `${again.length} more times`} in 30 days</h2>
						{#each again.slice(0, LISTED) as a (a.id)}
							<a class="other m" href="/alerts/{a.id}" data-replace>
								<span>{when(a.starts_at, clock.minute)}</span>
								<span class="mute">{dur(endOf(a, clock.minute) - a.starts_at)}</span>
							</a>
						{/each}
						{#if again.length > LISTED}
							<a class="other" href="/alerts">All alerts</a>
						{/if}
					</section>
				{/if}
			</aside>
		</div>
	</div>
{:else if detail.failed}
	<div class="page gone">
		{#if detail.missing}
			<h1>This alert is not kept any more</h1>
		{:else}
			<h1>No answer about this alert</h1>
			<p class="mute">{detail.failed}</p>
		{/if}
		<p><a class="btn" href="/alerts">All alerts</a></p>
	</div>
{/if}

<style>
	b {
		margin-left: auto;
		font-weight: 400;
	}
	.checks {
		position: absolute;
		inset: 10px 0;
	}
	.story {
		margin-top: 16px;
		min-height: 120px;
	}
	li {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 28px;
		font-size: 13px;
	}
	li time {
		min-width: 66px;
		color: var(--mute);
		font-size: 12px;
		white-space: nowrap;
	}
	.summary {
		margin-bottom: 10px;
		color: var(--ink2);
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	.other {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 28px;
		margin: 0 -8px;
		padding: 0 8px;
		border-radius: 8px;
		font-size: 13px;
	}
	.gone {
		padding-top: 72px;
	}
	.gone p {
		margin-top: 20px;
	}
	@media (hover: hover) and (pointer: fine) {
		.other:hover {
			background: var(--press);
		}
	}
	@media (max-width: 760px) {
		.story {
			min-height: 200px;
		}
		li {
			min-height: 36px;
			font-size: 15px;
		}
		li {
			align-items: baseline;
			padding: 6px 0;
		}
		.summary,
		.other {
			font-size: 15px;
		}
		.other {
			height: 46px;
		}
	}
</style>
