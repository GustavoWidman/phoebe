<!-- The app's icons, drawn on a 24 grid in one stroke weight, in the color of the text. -->
<script lang="ts" module>
	const PATHS = {
		fleet: 'M4 17a8 8 0 1 1 16 0M12 17l3.5-5.5M4 17h2M18 17h2M12 9v1.5',
		logs: 'M4 6h16M4 10.7h11M4 15.3h16M4 20h8',
		alerts: 'M6 16V11a6 6 0 1 1 12 0v5l1.5 2h-15zM10 20.5h4',
		search: 'M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.3 15.3 20 20',
		device:
			'M7.5 3h9A1.5 1.5 0 0 1 18 4.5v15a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 19.5v-15A1.5 1.5 0 0 1 7.5 3zM10.5 17.5h3',
		left: 'M14.5 6 8.5 12l6 6',
		right: 'm9.5 6 6 6-6 6',
		down: 'm6 9.5 6 6 6-6',
		close: 'm6 6 12 12M18 6 6 18',
		check: 'm5 12.5 4.5 4.5L19 7.5',
		copy: 'M9 9h10.5v10.5H9zM15 9V4.5H4.5V15H9'
	};
	export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
	let { name, size = 20 }: { name: IconName; size?: number } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
	<path d={PATHS[name]} />
</svg>

<style>
	path {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.5;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
