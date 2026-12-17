<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { openControls } from '$lib/ui.svelte';
	import type { Entity } from '$lib/types';
	import { reordered } from '$lib/homeLayout';
	import EditableCard from './EditableCard.svelte';
	import EntityTile from './EntityTile.svelte';
	import Sheet from './Sheet.svelte';
	import Icon from './Icon.svelte';

	let { visible, pins = $bindable(), dashboardEditing }: { visible: Entity[]; pins:string[]; dashboardEditing:boolean } = $props();
	type Scene = { id: string; name: string };
	let scenes = $state<Scene[]>([]);
	let running = $state('');
	let failures = $state<string[]>([]);

	let editing = $state(false);
	const key = () => 'h2.favorites.' + hub.user?.id;
	const favorites = $derived(pins.flatMap(id => visible.filter(e => e.id === id)));
	const room = (e: Entity) => hub.areas.find(a => a.id === e.area)?.name ?? 'Without a room';

	onMount(() => {
		get<Scene[]>('/scenes').then(data => scenes = data).catch(() => toast('Could not load scenes', 'error'));
	});

	function save(ids: string[]) {
		pins = ids;
		try { localStorage.setItem(key(), JSON.stringify(ids)); }
		catch { toast('Favorites will only last until you leave Home.', 'error'); }
	}

	function move(index: number, step: number) {
		const a = pins.indexOf(favorites[index].id);
		const b = pins.indexOf(favorites[index + step].id);
		const next = [...pins];
		[next[a], next[b]] = [next[b], next[a]];
		save(next);
	}

	async function apply(scene: Scene) {
		running = scene.id;
		failures = [];
		try {
			const response = await post<{ results: { entity_id: string; ok: boolean; error?: string }[] }>(
				'/scenes/' + encodeURIComponent(scene.id) + '/apply', { transition: 1 });
			failures = response.results.filter(r => !r.ok).map(r =>
				(hub.entities[r.entity_id]?.name ?? r.entity_id) + ' — ' + (r.error || 'Command failed'));
			if (!failures.length) toast(scene.name + ' applied');
		} catch { failures = ['Could not apply ' + scene.name]; }
		finally { running = ''; }
	}
</script>

{#if visible.length}
	<section class="mb-5">
		<div class="flex items-center justify-between">
			<h2 class="section-title">Favorites</h2>
			<button disabled={dashboardEditing} class="min-h-11 px-2 text-sm font-semibold text-accent" onclick={() => editing = true}>
				{favorites.length ? 'Edit favorites' : 'Add favorites'}
			</button>
		</div>
		<div class="grid grid-cols-2 {dashboardEditing ? 'gap-x-3 gap-y-8 mt-5' : 'gap-2.5'} sm:grid-cols-3 lg:grid-cols-4">
			{#each favorites as entity (entity.id)}
				<EditableCard group="favorites" id={entity.id} label={entity.name} editing={dashboardEditing}
					move={(a,b) => pins = reordered(pins,a,b)} remove={() => pins = pins.filter(id => id !== entity.id)}>
					<EntityTile {entity} onopen={openControls} />
				</EditableCard>
			{/each}
		</div>
	</section>
{/if}

<Sheet bind:open={editing} title="Edit favorites" subtitle="Saved in this browser">
	{#each [...favorites, ...visible.filter(e => !pins.includes(e.id))] as entity, i (entity.id)}
		{@const pinned = i < favorites.length}
		<div class="flex items-center border-b border-line py-1">
			<label class="flex min-h-12 flex-1 items-center gap-3">
				<input type="checkbox" class="size-5" checked={pinned}
					onchange={() => save(pinned ? pins.filter(id => id !== entity.id) : [...pins, entity.id])} />
				<span>{entity.name}<small class="block text-muted">{room(entity)}</small></span>
			</label>
			{#if pinned}
				{#each [-1, 1] as step}
					<button class="grid size-11 place-items-center disabled:opacity-25" disabled={!favorites[i + step]}
						aria-label={'Move ' + entity.name + (step < 0 ? ' up' : ' down')} onclick={() => move(i, step)}>
						<Icon name={step < 0 ? 'arrow-up' : 'arrow-down'} />
					</button>
				{/each}
			{/if}
		</div>
	{/each}
</Sheet>

{#if scenes.length}
	<section class="mb-6">
		<h2 class="section-title mb-3">Scenes</h2>
		<div class="flex gap-2 overflow-x-auto pb-2">
			{#each scenes as scene (scene.id)}
				<button class="flex h-11 shrink-0 items-center gap-2 rounded-full bg-surface px-4 text-sm font-semibold shadow-card disabled:opacity-60"
					disabled={dashboardEditing || !!running} onclick={() => apply(scene)}>
					<Icon name="play" size={16} class="text-accent" />
					{scene.name}{running === scene.id ? '…' : ''}
				</button>
			{/each}
		</div>
		{#if failures.length}
			<ul role="alert" class="text-sm text-alert">{#each failures as error}<li>{error}</li>{/each}</ul>
		{/if}
	</section>
{/if}
