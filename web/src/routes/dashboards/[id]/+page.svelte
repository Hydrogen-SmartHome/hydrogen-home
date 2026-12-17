<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { get, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { ui } from '$lib/ui.svelte';
	import { pickLayout, type Dashboard } from '$lib/dashboards';
	import DashboardGrid from '$lib/components/DashboardGrid.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let d = $state<Dashboard | null>(null);
	let error = $state('');
	let width = $state(typeof window !== 'undefined' ? window.innerWidth : 1024);
	const layout = $derived(pickLayout(page.url, width));
	const admin = $derived(hub.user?.is_admin ?? false);

	async function load() {
		try {
			d = await get<Dashboard>(`/dashboards/${page.params.id}`);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Couldn’t load the dashboard';
		}
	}
	onMount(() => {
		load();
		// Pick up newly published versions on wall panels that run for days.
		const t = setInterval(load, 120_000);
		return () => clearInterval(t);
	});
	const l = $derived(d?.published);
</script>

<svelte:window bind:innerWidth={width} />
<svelte:head><title>{d?.name ?? 'Dashboard'} · Hydrogen</title></svelte:head>

{#if error}
	<p class="rounded-2xl bg-alert-soft p-4 text-sm text-alert">{error}</p>
{:else if d}
	{#if !ui.kiosk}
		<div class="mb-5 flex items-center gap-3 pt-2">
			<h1 class="mr-auto large-title">{d.name}</h1>
			<a href="/dashboards/{d.id}?layout={layout}&kiosk" class="grid size-10 place-items-center rounded-full bg-surface-2" aria-label="Open as a wall panel" title="Open as a wall panel"><Icon name="maximize" size={17} /></a>
			{#if admin}<a href="/dashboards/{d.id}/edit" class="flex h-10 items-center gap-1.5 rounded-full bg-surface-2 px-4 text-sm font-medium"><Icon name="pencil" size={15} />Edit</a>{/if}
		</div>
	{/if}
	{#if l}
		{@const cards = layout === 'panel' && l.panel.length ? l.panel : l.phone}
		{#if cards.length}
			<DashboardGrid {cards} columns={layout === 'panel' && l.panel.length ? l.panel_columns : 2} />
		{:else}
			<p class="text-muted">This dashboard is empty.</p>
		{/if}
	{:else}
		<p class="text-muted">Not published yet.</p>
	{/if}
{/if}
