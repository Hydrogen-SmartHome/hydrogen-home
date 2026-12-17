<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { ui } from '$lib/ui.svelte';
	import { toast } from '$lib/toast.svelte';
	import type { Card } from '$lib/dashboards';
	import EntityTile from './EntityTile.svelte';
	import History from './History.svelte';
	import Icon from './Icon.svelte';

	let { card, editing = false }: { card: Card; editing?: boolean } = $props();
	const entity = $derived(card.entity_id ? hub.entities[card.entity_id] : undefined);
	const st = $derived(card.entity_id ? hub.states[card.entity_id] : undefined);

	// Camera: refresh the snapshot every 10 s while visible.
	let tick = $state(0);
	onMount(() => {
		if (card.type !== 'camera') return;
		const t = setInterval(() => document.visibilityState === 'visible' && tick++, 10_000);
		return () => clearInterval(t);
	});
	const snapshot = $derived.by(() => {
		const url = st?.a?.snapshot_url as string | undefined;
		if (!url) return null;
		return url + (url.includes('?') ? '&' : '?') + 't=' + tick;
	});

	// Energy today and scenes come from the API.
	let energy = $state<{ used: number; cost: number | null; currency: string } | null>(null);
	let scenes = $state<{ id: string; name: string }[]>([]);
	onMount(() => {
		if (card.type === 'energy') {
			const load = () =>
				get<any>('/energy?period=day')
					.then((r) => (energy = { used: r.totals.consumption, cost: r.totals.cost, currency: r.currency }))
					.catch(() => {});
			load();
			const t = setInterval(load, 300_000);
			return () => clearInterval(t);
		}
		if (card.type === 'scene') get<{ id: string; name: string }[]>('/scenes').then((s) => (scenes = s));
	});
	const scene = $derived(scenes.find((s) => s.id === card.scene_id));
	async function applyScene() {
		if (editing || !card.scene_id) return;
		const r = await post<{ results: { ok: boolean }[] }>(`/scenes/${card.scene_id}/apply`, { transition: 1 });
		const bad = r.results.filter((x) => !x.ok).length;
		toast(bad ? `${bad} device${bad > 1 ? 's' : ''} didn’t respond` : `${scene?.name ?? 'Scene'} on`, bad ? 'error' : 'info');
	}

	const people = $derived(Object.values(hub.entities).filter((e) => e.integration === 'presence' && e.capabilities?.person));
</script>

<div class="h-full min-h-0 {editing ? 'pointer-events-none' : ''}">
	{#if card.type === 'heading'}
		<h2 class="flex h-full items-end pb-1 text-xl font-semibold">{card.title || 'Heading'}</h2>
	{:else if (card.type === 'entity' || card.type === 'history' || card.type === 'camera') && !entity}
		<div class="grid h-full place-items-center rounded-[22px] bg-surface-2 p-3 text-center text-sm text-muted">
			{card.entity_id ? 'Device not found' : 'Pick a device'}
		</div>
	{:else if card.type === 'entity' && entity}
		<div class="h-full [&>*]:h-full"><EntityTile {entity} onopen={(e) => (ui.control = e)} /></div>
	{:else if card.type === 'history' && entity}
		<div class="h-full overflow-hidden rounded-[22px] bg-surface p-4 shadow-card">
			<div class="mb-2 truncate font-medium">{card.title || entity.name}</div>
			<History {entity} />
		</div>
	{:else if card.type === 'camera' && entity}
		<div class="relative h-full overflow-hidden rounded-[22px] bg-black shadow-card">
			{#if snapshot}
				<img src={snapshot} alt={entity.name} class="h-full w-full object-cover" />
			{:else}
				<div class="grid h-full place-items-center text-sm text-white/70"><Icon name="camera" size={28} /></div>
			{/if}
			<span class="absolute bottom-2 left-3 text-sm font-medium text-white drop-shadow">{card.title || entity.name}</span>
		</div>
	{:else if card.type === 'scene'}
		<button class="flex h-full w-full items-center gap-3 rounded-[22px] bg-surface p-4 text-left shadow-card" onclick={applyScene}>
			<span class="grid size-10 shrink-0 place-items-center rounded-full bg-warm-soft text-warm"><Icon name="palette" size={19} /></span>
			<span class="truncate font-medium">{card.title || scene?.name || 'Scene'}</span>
		</button>
	{:else if card.type === 'energy'}
		<a href="/energy" class="flex h-full items-center gap-3 rounded-[22px] bg-surface p-4 shadow-card">
			<span class="grid size-10 shrink-0 place-items-center rounded-full bg-warm-soft text-warm"><Icon name="zap" size={19} /></span>
			<span class="min-w-0">
				<span class="block text-sm text-muted">{card.title || 'Energy today'}</span>
				<span class="block text-xl font-semibold tabular">
					{energy ? `${energy.used.toFixed(1)} kWh` : '–'}
					{#if energy?.cost != null}<span class="text-sm font-normal text-muted">· {new Intl.NumberFormat(undefined, { style: 'currency', currency: energy.currency }).format(energy.cost)}</span>{/if}
				</span>
			</span>
		</a>
	{:else if card.type === 'people'}
		<a href="/people" class="flex h-full items-center gap-3 rounded-[22px] bg-surface p-4 shadow-card">
			<span class="grid size-10 shrink-0 place-items-center rounded-full bg-accent-soft text-accent"><Icon name="users" size={19} /></span>
			<span class="flex min-w-0 flex-wrap gap-1.5">
				{#each people as p (p.id)}
					{@const home = hub.states[p.id]?.v === 'home'}
					<span class="rounded-full px-2.5 py-0.5 text-sm {home ? 'bg-ok-soft text-ok' : 'bg-surface-2 text-muted'}">{p.name}</span>
				{:else}
					<span class="text-sm text-muted">Add people to see who’s home</span>
				{/each}
			</span>
		</a>
	{/if}
</div>
