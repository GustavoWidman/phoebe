<!-- An address that names something the fleet does not have. -->
<script lang="ts">
	let { what, name }: { what: string; name: string } = $props();
</script>

<div class="page">
	<h1>No {what} is called {name}</h1>
	<p><a class="btn" href="/">Back to the fleet</a></p>
</div>

<style>
	.page {
		padding-top: 72px;
	}
	p {
		margin-top: 20px;
	}
	h1 {
		overflow-wrap: anywhere;
	}
</style>
