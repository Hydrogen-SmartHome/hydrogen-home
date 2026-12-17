<script lang="ts">
	import type { Card } from '$lib/dashboards';
	import DashboardCard from './DashboardCard.svelte';

	let { cards, columns }: { cards: Card[]; columns: number } = $props();
</script>

<!-- Cells are square-ish; a card spans w columns and h rows. -->
<div class="grid grid-flow-row-dense gap-3" style="grid-template-columns: repeat({columns}, minmax(0, 1fr)); grid-auto-rows: minmax(104px, auto);">
	{#each cards as c (c.id)}
		<div style="grid-column: span {Math.min(c.w, columns)}; grid-row: span {c.h};" class="min-w-0">
			<DashboardCard card={c} />
		</div>
	{/each}
</div>
