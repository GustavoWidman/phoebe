<!-- One of a few: a row of buttons of which one is on. The arrow keys move along it. -->
<script lang="ts" generics="T extends string">
	let {
		label,
		options,
		value,
		choose,
		wide = false
	}: {
		label: string;
		options: readonly (readonly [T, string])[];
		/** the one that is on; nothing when none is */
		value: T | null;
		choose: (value: T) => void;
		/** as wide as there is room for */
		wide?: boolean;
	} = $props();

	function key(e: KeyboardEvent) {
		const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
		if (!by) return;
		e.preventDefault();
		e.stopPropagation();
		const at = options.findIndex(([v]) => v === value);
		const next = (at + by + options.length) % options.length;
		choose(options[next][0]);
		(e.currentTarget as HTMLElement).querySelectorAll('button')[next].focus();
	}
	const tabbed = $derived(options.some(([v]) => v === value) ? value : options[0][0]);
</script>

<!-- svelte-ignore a11y_interactive_supports_focus: the buttons in it take the focus -->
<div class="choice" class:wide role="radiogroup" aria-label={label} onkeydown={key}>
	{#each options as [v, say] (v)}
		<button
			type="button"
			role="radio"
			aria-checked={v === value}
			tabindex={v === tabbed ? 0 : -1}
			onclick={() => choose(v)}
		>
			{say}
		</button>
	{/each}
</div>

<style>
	.choice {
		display: inline-flex;
		gap: 2px;
	}
	button {
		height: 28px;
		padding: 0 10px;
		border: 1px solid transparent;
		border-radius: 8px;
		color: var(--mute);
		font-size: 13px;
		text-align: center;
		white-space: nowrap;
	}
	button[aria-checked='true'] {
		color: var(--ink);
		background: var(--bg2);
		border-color: var(--rule);
	}
	.wide {
		display: flex;
	}
	.wide button {
		flex: 1;
	}
	@media (hover: hover) and (pointer: fine) {
		button:hover {
			color: var(--ink);
		}
	}
	@media (max-width: 760px) {
		.choice {
			gap: 0;
			padding: 2px;
			background: var(--bg2);
			border-radius: 12px;
		}
		button {
			position: relative;
			height: 32px;
			min-width: 40px;
			font-size: 14px;
			border: 0;
		}
		/* as tall to the finger as a finger needs */
		button::before {
			content: '';
			position: absolute;
			inset: -6px 0;
		}
		button[aria-checked='true'] {
			background: var(--raise);
		}
	}
</style>
