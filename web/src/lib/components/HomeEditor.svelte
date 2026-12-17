<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { emptyLayout, ordered, sections, type Layout } from '$lib/homeLayout';
	import Icon from './Icon.svelte';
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

	function move(ids: string[], index: number, step: number) {
		const next = index + step;
		[ids[index], ids[next]] = [ids[next], ids[index]];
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
	<ul class="divide-y divide-line rounded-2xl bg-surface-2 px-3">
		{#each draft[group] as id, i (id)}
			{@const key = group + ':' + id}
			{@const label = names[id]}
			<li class="flex min-h-13 items-center gap-1">
				<label class="flex min-h-11 min-w-0 flex-1 items-center gap-2 text-sm font-medium">
					<input type="checkbox" class="size-5 shrink-0 accent-accent" checked={!draft.hidden.includes(key)}
						onchange={e => draft.hidden = e.currentTarget.checked ? draft.hidden.filter(k => k !== key) : [...draft.hidden, key]}/>
					<span class="[overflow-wrap:anywhere]">{label}</span>
				</label>
				{#each [-1,1] as step}
					<button class="grid size-11 shrink-0 place-items-center text-accent disabled:opacity-20"
						aria-label={'Move ' + label + (step < 0 ? ' up' : ' down')}
						disabled={i + step < 0 || i + step >= draft[group].length}
						onclick={() => move(draft[group], i, step)}>
						<Icon name={step < 0 ? 'arrow-up' : 'arrow-down'} size={18}/>
					</button>
				{/each}
			</li>
		{/each}
	</ul>
{/snippet}

<Sheet bind:open title="Edit dashboard" subtitle="Your Home layout in this browser">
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
