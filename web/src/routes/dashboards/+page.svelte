<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { get, post, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { relativeTime } from '$lib/format';
	import type { Summary } from '$lib/dashboards';
	import Icon from '$lib/components/Icon.svelte';

	let list = $state<Summary[]>([]);
	let loaded = $state(false);
	const admin = $derived(hub.user?.is_admin ?? false);

	onMount(async () => {
		list = await get<Summary[]>('/dashboards');
		loaded = true;
	});

	async function create() {
		const name = prompt('Name the dashboard', 'Wall panel');
		if (!name) return;
		try {
			const d = await post<{ id: string }>('/dashboards', { name });
			goto(`/dashboards/${d.id}/edit`);
		} catch (e) {
			toast(e instanceof ApiError ? e.message : 'Couldn’t create it', 'error');
		}
	}
</script>

<svelte:head><title>Dashboards · Hydrogen</title></svelte:head>

<div class="mb-6 flex items-center gap-3 pt-2">
	<h1 class="mr-auto large-title">Dashboards</h1>
	{#if admin}
		<button class="flex h-10 items-center gap-1.5 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink" onclick={create}><Icon name="plus" size={16} />New</button>
	{/if}
</div>

<ul class="grid gap-3 sm:grid-cols-2">
	{#each list as d (d.id)}
		<li class="flex items-center gap-4 rounded-[22px] bg-surface p-4 shadow-card">
			<span class="grid size-11 shrink-0 place-items-center rounded-2xl bg-accent-soft text-accent"><Icon name="layout" size={20} /></span>
			<a href={d.published ? `/dashboards/${d.id}` : `/dashboards/${d.id}/edit`} class="min-w-0 flex-1">
				<span class="block truncate font-semibold">{d.name}</span>
				<span class="block text-xs text-muted">
					{d.published ? `Published ${relativeTime(d.published_at ?? d.updated_at)}` : 'Draft, not published yet'}{d.published && d.unpublished_changes && admin ? ' · unpublished changes' : ''}
				</span>
			</a>
			{#if admin}
				<a href="/dashboards/{d.id}/edit" class="grid size-9 place-items-center rounded-full text-muted hover:bg-surface-2" aria-label="Edit {d.name}"><Icon name="pencil" size={16} /></a>
			{/if}
		</li>
	{:else}
		{#if loaded}
			<li class="col-span-full rounded-[28px] bg-surface p-8 text-center shadow-card">
				<Icon name="layout" size={32} class="mx-auto text-muted" />
				<h2 class="mt-3 text-lg font-semibold">Arrange your own views</h2>
				<p class="mx-auto mt-1 max-w-md text-sm text-muted">Put controls, graphs and cameras where you want them, with one layout for phones and one for a wall panel. Preview before you publish.</p>
			</li>
		{/if}
	{/each}
</ul>
