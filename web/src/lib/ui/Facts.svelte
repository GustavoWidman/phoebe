<!-- Names and what they stand for, in a column beside a screen. -->
<script lang="ts">
	let {
		of
	}: { of: readonly (readonly [name: string, value: string, href?: string] | null | false)[] } =
		$props();
</script>

<dl>
	{#each of as fact, i (i)}
		{#if fact}
			<dt>{fact[0]}</dt>
			<dd>
				{#if fact[2]}<a class="link" href={fact[2]}>{fact[1]}</a>{:else}{fact[1]}{/if}
			</dd>
		{/if}
	{/each}
</dl>

<style>
	dl {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: 4px 16px;
		font-size: 13px;
	}
	dt {
		color: var(--mute);
	}
	dd {
		text-align: right;
		overflow-wrap: anywhere;
	}
	@media (max-width: 760px) {
		dl {
			gap: 8px 16px;
			font-size: 15px;
		}
	}
</style>
