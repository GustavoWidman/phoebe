<!-- This device: who is signed in on it, how it looks, what it is told; and the nodes. -->
<script lang="ts">
	import { account } from '#lib/auth/account.svelte.ts';
	import { clock } from '#lib/data/clock.svelte.ts';
	import { fleet } from '#lib/data/fleet.svelte.ts';
	import { date, dur } from '#lib/derive/format.ts';
	import Notifications from '#lib/push/Notifications.svelte';
	import { KEYS } from '#lib/shell/keys.svelte.ts';
	import Choice from '#lib/ui/Choice.svelte';
	import Facts from '#lib/ui/Facts.svelte';
	import Glyph from '#lib/ui/Glyph.svelte';
	import { noun } from '#lib/ui/platform.ts';
	import { themes } from '#lib/ui/theme.svelte.ts';
	import { viewport } from '#lib/ui/viewport.svelte.ts';

	const THEMES = [
		['auto', 'System'],
		['light', 'Light'],
		['dark', 'Dark']
	] as const;
	const viewer = $derived(account.live ? account.session!.viewer : null);
	const word = noun();
	const PARTS = [
		['prometheus', 'Prometheus'],
		['loki', 'Loki'],
		['alertmanager', 'Alertmanager'],
		['blackbox', 'Blackbox']
	] as const;
</script>

<div class="page">
	<h1>This {word}</h1>
	<div class="columns">
		<div class="main">
			<section>
				<h2>Appearance</h2>
				<Choice label="Theme" options={THEMES} value={themes.theme} choose={(t) => themes.set(t)} />
			</section>
			<Notifications name={viewer?.device ?? word} />
			{#if viewer}
				<section>
					<h2>Session</h2>
					<Facts
						of={[
							['Signed in as', viewer.login],
							['Device', viewer.device],
							[
								'Until',
								`${date(viewer.expires_at)}, ${dur(viewer.expires_at - clock.minute)} from now`
							]
						]}
					/>
				</section>
			{/if}
		</div>
		<aside>
			<section>
				<h2>Nodes</h2>
				{#each fleet.nodes as node (node.name)}
					{@const down = PARTS.filter(([part]) => !node[part]).map(([, say]) => say)}
					<p>
						<Glyph
							is={!down.length ? 'ok' : down.length === PARTS.length ? 'bad' : 'warn'}
							size={10}
						/>
						{node.name}
						<span>
							{down.length === PARTS.length
								? 'does not answer'
								: down.length
									? `without ${down.join(', ')}`
									: node.name === fleet.servedBy
										? 'serves this page'
										: ''}
						</span>
					</p>
				{/each}
			</section>
			{#if !viewport.phone}
				<section>
					<h2>Keys</h2>
					<dl>
						{#each KEYS as [key, does] (key)}
							<dt class="m">{key}</dt>
							<dd>{does}</dd>
						{/each}
					</dl>
				</section>
			{/if}
		</aside>
	</div>
</div>

<style>
	h1 {
		padding: 24px 0 20px;
	}
	.main {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 28px;
		max-width: 560px;
	}
	h2 {
		margin-bottom: 8px;
	}
	aside p {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 28px;
		font-size: 13px;
	}
	aside span {
		margin-left: auto;
		color: var(--mute);
	}
	dl {
		display: grid;
		grid-template-columns: 52px 1fr;
		gap: 6px 12px;
		font-size: 13px;
	}
	dt {
		color: var(--mute);
		font-size: 12px;
		line-height: 19px;
		white-space: pre;
	}
	@media (max-width: 760px) {
		h1 {
			padding: 4px 0 20px;
		}
		aside p {
			height: 40px;
			font-size: 15px;
		}
	}
</style>
