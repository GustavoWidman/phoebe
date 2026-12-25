<!--
	What comes up over a screen. On the phone it is a sheet that rises from the bottom and goes
	back down by its grip; on the desktop, a window near the top.
-->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import Icon from './Icon.svelte';
	import { viewport } from './viewport.svelte.ts';

	let {
		label,
		title = null,
		tall = false,
		close,
		children
	}: {
		label: string;
		/** what heads it on the phone */
		title?: string | null;
		/** as tall as it can be from the start, for what grows and shrinks inside */
		tall?: boolean;
		/** it is gone */
		close: () => void;
		children: Snippet<[leave: () => void]>;
	} = $props();

	const LEAVES = 260;
	let dialog: HTMLDialogElement;
	let card: HTMLElement;
	let leaving = $state(false);
	/** how far the finger has pulled it down */
	let pulled = $state(0);
	let holding = $state(false);

	$effect(() => {
		dialog.showModal();
		// left to itself, it would put the focus on the button that closes it
		if (!dialog.querySelector('[autofocus]')) card.focus();
	});

	export function leave() {
		if (leaving) return;
		leaving = true;
		setTimeout(
			() => dialog?.close(),
			matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : LEAVES
		);
	}

	let startY = 0;
	let lastY = 0;
	let lastAt = 0;
	let speed = 0;
	const grip = {
		onpointerdown(e: PointerEvent) {
			if (!viewport.phone || (e.target as Element).closest('button')) return;
			(e.currentTarget as Element).setPointerCapture(e.pointerId);
			holding = true;
			startY = lastY = e.clientY;
			lastAt = e.timeStamp;
			speed = 0;
		},
		onpointermove(e: PointerEvent) {
			if (!holding) return;
			speed = (e.clientY - lastY) / Math.max(1, e.timeStamp - lastAt);
			lastY = e.clientY;
			lastAt = e.timeStamp;
			pulled = Math.max(0, e.clientY - startY);
		},
		onpointerup() {
			if (!holding) return;
			holding = false;
			if (pulled > 110 || speed > 0.5) leave();
			else pulled = 0;
		},
		onpointercancel() {
			holding = false;
			pulled = 0;
		}
	};
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions: Escape closes it -->
<dialog
	bind:this={dialog}
	aria-label={label}
	class:leaving
	class:holding
	class:tall
	style:--pulled="{pulled}px"
	onclose={close}
	oncancel={(e) => (e.preventDefault(), leave())}
	onclick={(e) => e.target === dialog && leave()}
>
	<div class="card" bind:this={card} tabindex="-1">
		{#if viewport.phone}
			<div class="grip" role="presentation" {...grip}>
				<i></i>
				{#if title}
					<div class="head">
						<h2 class="ell">{title}</h2>
						<button class="icon" type="button" aria-label="Close" onclick={leave}>
							<Icon name="close" />
						</button>
					</div>
				{/if}
			</div>
		{/if}
		<div class="body">{@render children(leave)}</div>
	</div>
</dialog>

<style>
	dialog {
		width: min(560px, 90vw);
		max-width: none;
		max-height: none;
		inset: 12vh 0 auto;
		margin: 0 auto;
		border: 1px solid var(--rule2);
		border-radius: 12px;
		background: var(--panel);
		color: var(--ink);
		overflow: hidden;
	}
	dialog::backdrop {
		background: var(--scrim);
	}
	.card {
		outline: 0;
	}
	.leaving {
		opacity: 0;
	}
	.leaving::backdrop {
		opacity: 0;
	}
	@media (max-width: 760px) {
		dialog {
			width: 100%;
			height: auto;
			max-height: calc(100dvh - env(safe-area-inset-top) - 32px);
			inset: auto 0 0;
			margin: 0;
			border-width: 1px 0 0;
			border-radius: 16px 16px 0 0;
			transform: translateY(var(--pulled));
			transition: transform 0.26s var(--e);
		}
		dialog[open] {
			display: flex;
			animation: rise 0.36s var(--e);
		}
		dialog::backdrop {
			animation: dim 0.3s;
			transition: opacity 0.26s;
		}
		.tall {
			height: calc(100dvh - env(safe-area-inset-top) - 32px);
		}
		.holding {
			transition: none;
		}
		.leaving {
			opacity: 1;
			transform: translateY(100%);
		}
		.card {
			display: flex;
			flex-direction: column;
			width: 100%;
			min-height: 0;
		}
		.grip {
			flex: none;
			touch-action: none;
		}
		i {
			display: block;
			width: 36px;
			height: 4px;
			margin: 8px auto;
			border-radius: 2px;
			background: var(--faint);
		}
		.head {
			display: flex;
			align-items: center;
			justify-content: space-between;
			padding: 0 6px 4px 20px;
		}
		.body {
			flex: 1;
			min-height: 0;
			padding: 4px 20px calc(20px + env(safe-area-inset-bottom));
			overflow: hidden auto;
			overscroll-behavior: contain;
		}
	}
	@keyframes rise {
		from {
			transform: translateY(100%);
		}
	}
	@keyframes dim {
		from {
			opacity: 0;
		}
	}
	:global(html:has(dialog[open])) {
		overflow: hidden;
	}
</style>
