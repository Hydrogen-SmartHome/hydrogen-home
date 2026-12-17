<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { emptyLayout, ordered, sections, type Layout } from '$lib/homeLayout';
	import Icon from './Icon.svelte';
	import LayoutList from './LayoutList.svelte';
	import Sheet from './Sheet.svelte';

	let { layout = $bindable(), storageKey }: { layout: Layout; storageKey: string } = $props();
	let open = $state(false);
	let draft = $state<Layout>(emptyLayout());
	const rooms = $derived(Object.fromEntries(hub.areas.map(a => [a.id, a.name])));

	function prepare(value: Layout) {
		draft = {
			sections: ordered(value.sections, Object.keys(sections)),
			rooms: ordered(value.rooms, hub.areas.map(a => a.id)),
			hidden: [...value.hidden]
		};
	}

	function save() {
		try {
			localStorage.setItem(storageKey, JSON.stringify(draft));
		} catch {
			toast('Browser storage is blocked. Changes will last until you leave Home.', 'error');
		}
		layout = $state.snapshot(draft);
		open = false;
	}
</script>

<button class="chrome absolute top-4 right-4 flex h-10 items-center gap-1.5 rounded-full px-3 text-sm font-semibold text-tile-ink"
	aria-label="Edit dashboard" onclick={() => { prepare(layout); open = true; }}>
	<Icon name="pencil" size={16}/><span class="hidden sm:inline">Edit</span>
</button>

{#snippet rows(group: 'sections' | 'rooms', names: Record<string,string>)}
	{@const shown = draft[group].filter(id => !draft.hidden.includes(group + ':' + id))}
	{@const removed = draft[group].filter(id => draft.hidden.includes(group + ':' + id))}
	<LayoutList ids={shown} {names}
		reorder={ids => {
			let i = 0;
			draft[group] = draft[group].map(id => shown.includes(id) ? ids[i++] : id);
		}}
		remove={id => draft.hidden = [...draft.hidden, group + ':' + id]}/>
	{#if removed.length}
		<div class="mt-3 flex flex-wrap gap-2">
			{#each removed as id (id)}
				<button class="flex min-h-11 items-center gap-1 rounded-full bg-accent-soft px-3 text-sm font-medium text-accent"
					aria-label={'Add back ' + names[id]}
					onclick={() => draft.hidden = draft.hidden.filter(key => key !== group + ':' + id)}>
					<Icon name="plus" size={16}/> {names[id]}
				</button>
			{/each}
		</div>
	{/if}
{/snippet}

<Sheet bind:open title="Edit dashboard" subtitle="Your Home layout in this browser">
	<p class="mb-4 text-sm text-muted">Drag the handles to reorder. The trash button removes an item from Home only. Tap + to add it back.</p>
	<h3 class="mb-2 font-semibold">Sections</h3>
	{@render rows('sections', sections)}
	<p class="mt-2 text-xs text-muted">Add-on cards appear when their devices report data.</p>
	{#if draft.rooms.length}
		<h3 class="mt-5 mb-2 font-semibold">Room cards</h3>
		{@render rows('rooms', rooms)}
		<p class="mt-2 text-xs text-muted">Hidden rooms are still included in search and status totals.</p>
	{/if}
	<div class="sticky bottom-0 flex flex-wrap items-center justify-between gap-2 bg-surface py-3">
		<button class="min-h-11 text-sm font-medium text-accent" onclick={() => prepare(emptyLayout())}>Reset layout</button>
		<div class="flex gap-2">
			<button class="min-h-11 px-2 text-sm font-medium" onclick={() => open = false}>Cancel</button>
			<button class="h-11 rounded-full bg-accent px-5 text-sm font-semibold text-accent-ink" onclick={save}>Save</button>
		</div>
	</div>
</Sheet>
