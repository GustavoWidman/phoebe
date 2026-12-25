<!-- How a thing is: a shape first and a color second, so that it reads without color. -->
<script lang="ts" module>
	import type { Health } from '#lib/derive/status.ts';

	const SHAPES: Record<Health | 'note', string> = {
		ok: 'M6 2.4a3.6 3.6 0 1 0 0 7.2 3.6 3.6 0 0 0 0-7.2Z',
		warn: 'M6 1.2 11.2 10.4H.8Z',
		bad: 'M2.6 1 6 4.4 9.4 1 11 2.6 7.6 6 11 9.4 9.4 11 6 7.6 2.6 11 1 9.4 4.4 6 1 2.6Z',
		rest: 'M6.4 1.2A4.9 4.9 0 1 0 10.9 7.7 4.2 4.2 0 0 1 6.4 1.2Z',
		unknown: 'M2 5.2h8v1.6H2Z',
		note: 'M6 2.8 9.2 6 6 9.2 2.8 6Z'
	};
	const SAY: Record<Health | 'note', string> = {
		ok: 'up',
		warn: 'worth a look',
		bad: 'not working',
		rest: 'resting',
		unknown: 'not known',
		note: 'note'
	};
</script>

<script lang="ts">
	let { is, size = 11 }: { is: Health | 'note'; size?: number } = $props();
</script>

<svg viewBox="0 0 12 12" width={size} height={size} role="img" aria-label={SAY[is]} data-is={is}>
	<path d={SHAPES[is]} />
</svg>

<style>
	path {
		fill: var(--mute);
	}
	[data-is='ok'] path {
		fill: var(--ok);
	}
	[data-is='warn'] path {
		fill: var(--warn);
	}
	[data-is='bad'] path {
		fill: var(--bad);
	}
</style>
