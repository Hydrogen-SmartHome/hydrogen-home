<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get, put, post, del, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { CARD_TYPES, newCardId, type Card, type CardType, type Dashboard, type Layouts } from '$lib/dashboards';
	import DashboardCard from '$lib/components/DashboardCard.svelte';
	import DashboardGrid from '$lib/components/DashboardGrid.svelte';
	import EntityPicker from '$lib/components/EntityPicker.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import type { Kind } from '$lib/types';

	let d = $state<Dashboard | null>(null);
	let draft = $state<Layouts>({ phone: [], panel: [], panel_columns: 4 });
	let name = $state('');
	let layout = $state<'phone' | 'panel'>('phone');
	let selected = $state<string | null>(null);
	let preview = $state(false);
	let saveState = $state<'saved' | 'saving' | 'error'>('saved');
	let unpublished = $state(false);
	let scenes = $state<{ id: string; name: string }[]>([]);
	let loaded = false;

	onMount(async () => {
		if (!hub.user?.is_admin) return goto(`/dashboards/${page.params.id}`);
		d = await get<Dashboard>(`/dashboards/${page.params.id}`);
		draft = d.draft ?? { phone: [], panel: [], panel_columns: 4 };
		name = d.name;
		unpublished = d.unpublished_changes;
		scenes = await get('/scenes');
		layout = window.innerWidth >= 900 && draft.panel.length ? 'panel' : 'phone';
		loaded = true;
	});

	const cards = $derived(layout === 'phone' ? draft.phone : draft.panel);
	const columns = $derived(layout === 'phone' ? 2 : draft.panel_columns);
	const card = $derived(cards.find((c) => c.id === selected));

	// Autosave the draft shortly after each change.
	let timer: ReturnType<typeof setTimeout> | null = null;
	$effect(() => {
		const snapshot = JSON.stringify(draft) + name;
		if (!loaded) return;
		void snapshot;
		saveState = 'saving';
		if (timer) clearTimeout(timer);
		timer = setTimeout(save, 700);
	});
	async function save() {
		try {
			const r = await put<{ unpublished_changes: boolean }>(`/dashboards/${page.params.id}`, { name, draft: $state.snapshot(draft) });
			unpublished = r.unpublished_changes;
			saveState = 'saved';
		} catch (e) {
			saveState = 'error';
			toast(e instanceof ApiError ? e.message : 'Couldn’t save the draft', 'error');
		}
	}

	function setCards(list: Card[]) {
		if (layout === 'phone') draft.phone = list;
		else draft.panel = list;
	}
	function add(type: CardType) {
		const t = CARD_TYPES.find((x) => x.type === type)!;
		const c: Card = { id: newCardId(), type, w: Math.min(t.w, columns), h: t.h };
		if (type === 'heading') c.title = 'Heading';
		setCards([...cards, c]);
		selected = c.id;
	}
	function patchCard(p: Partial<Card>) {
		setCards(cards.map((c) => (c.id === selected ? { ...c, ...p } : c)));
	}
	function move(id: string, to: number) {
		const list = [...cards];
		const from = list.findIndex((c) => c.id === id);
		if (from < 0 || to < 0 || to >= list.length) return;
		const [c] = list.splice(from, 1);
		list.splice(to, 0, c);
		setCards(list);
	}
	function remove() {
		setCards(cards.filter((c) => c.id !== selected));
		selected = null;
	}
	function copyToOther() {
		if (!card) return;
		const other = layout === 'phone' ? 'panel' : 'phone';
		const max = other === 'phone' ? 2 : draft.panel_columns;
		draft[other] = [...draft[other], { ...card, id: newCardId(), w: Math.min(card.w, max) }];
		toast(`Added to the ${other === 'phone' ? 'phone' : 'wall panel'} layout`);
	}
	function copyLayout() {
		const from = layout === 'phone' ? draft.panel : draft.phone;
		setCards(from.map((c) => ({ ...c, id: newCardId(), w: Math.min(c.w, columns) })));
	}
	function setColumns(n: number) {
		draft.panel_columns = n;
		draft.panel = draft.panel.map((c) => ({ ...c, w: Math.min(c.w, n) }));
	}

	// Drag to reorder.
	let dragging = $state<string | null>(null);
	function drop(target: string) {
		if (!dragging || dragging === target) return;
		move(dragging, cards.findIndex((c) => c.id === target));
		dragging = null;
	}

	async function publish() {
		if (timer) {
			clearTimeout(timer);
			await save();
		}
		try {
			await post(`/dashboards/${page.params.id}/publish`);
			unpublished = false;
			toast('Published');
		} catch (e) {
			toast(e instanceof ApiError ? e.message : 'Couldn’t publish', 'error');
		}
	}
	async function discard() {
		if (!confirm('Throw away the changes since the last publish?')) return;
		await post(`/dashboards/${page.params.id}/discard`);
		d = await get<Dashboard>(`/dashboards/${page.params.id}`);
		loaded = false;
		draft = d.draft!;
		unpublished = false;
		selected = null;
		setTimeout(() => (loaded = true));
	}
	async function removeDashboard() {
		if (!confirm(`Delete ${name}?`)) return;
		await del(`/dashboards/${page.params.id}`);
		goto('/dashboards');
	}

	const entityKinds = (t: CardType): Kind[] | undefined => (t === 'camera' ? ['camera'] : t === 'history' ? ['sensor', 'binary_sensor', 'climate', 'light', 'switch'] : undefined);
	const field = 'mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3';
</script>

<svelte:head><title>Edit {name} · Hydrogen</title></svelte:head>

{#if d}
	<div class="mb-4 flex flex-wrap items-center gap-2 pt-2">
		<a href="/dashboards" class="grid size-9 place-items-center rounded-full hover:bg-surface-2" aria-label="Back to dashboards"><Icon name="chevron-left" size={18} /></a>
		<input bind:value={name} aria-label="Dashboard name" maxlength="64" class="mr-auto min-w-0 flex-1 rounded-lg bg-transparent text-2xl font-semibold outline-none focus:bg-surface-2 focus:px-2" />
		<span class="text-xs text-muted" aria-live="polite">{saveState === 'saving' ? 'Saving…' : saveState === 'error' ? 'Not saved' : unpublished ? 'Draft saved' : 'Published'}</span>
		{#if unpublished && d.published}<button class="h-10 rounded-full bg-surface-2 px-4 text-sm font-medium" onclick={discard}>Discard</button>{/if}
		<button class="h-10 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink disabled:opacity-50" disabled={!unpublished || saveState !== 'saved'} onclick={publish}>Publish</button>
	</div>

	<div class="mb-4 flex flex-wrap items-center gap-2">
		<div class="flex rounded-full bg-surface-2 p-0.5" role="group" aria-label="Layout">
			{#each [['phone', 'Phone', 'smartphone'], ['panel', 'Wall panel', 'monitor']] as const as [k, l, i] (k)}
				<button
					class="flex h-8 items-center gap-1.5 rounded-full px-3.5 text-[13px] font-medium {layout === k ? 'bg-segment text-ink shadow-[0_1px_3px_rgb(0_0_0/0.12)]' : 'text-muted'}"
					aria-pressed={layout === k}
					onclick={() => {
						layout = k;
						selected = null;
					}}><Icon name={i} size={14} />{l}</button
				>
			{/each}
		</div>
		{#if layout === 'panel'}
			<label class="flex items-center gap-2 text-sm text-muted"
				>Columns
				<select value={draft.panel_columns} onchange={(e) => setColumns(Number((e.currentTarget as HTMLSelectElement).value))} class="h-9 rounded-xl bg-surface-2 px-2 text-ink">
					{#each [2, 3, 4, 5, 6, 7, 8] as n (n)}<option value={n}>{n}</option>{/each}
				</select>
			</label>
		{/if}
		<button class="ml-auto flex h-9 items-center gap-1.5 rounded-full px-3.5 text-sm font-medium {preview ? 'bg-ink text-bg' : 'bg-surface-2'}" aria-pressed={preview} onclick={() => (preview = !preview)}><Icon name="eye" size={15} />Preview</button>
	</div>

	{#if preview}
		<p class="mb-3 text-sm text-muted">This is how the {layout === 'phone' ? 'phone' : 'wall panel'} layout will look once published.</p>
		<div class="mx-auto rounded-[32px] border border-line bg-bg p-4 {layout === 'phone' ? 'max-w-[390px]' : ''}">
			{#if cards.length}<DashboardGrid {cards} {columns} />{:else}<p class="p-8 text-center text-muted">Nothing here yet.</p>{/if}
		</div>
	{:else}
		<div class="grid gap-5 lg:grid-cols-[1fr_320px]">
			<div>
				<div class="mb-3 flex flex-wrap gap-2" role="group" aria-label="Add a card">
					{#each CARD_TYPES as t (t.type)}
						<button class="flex h-9 items-center gap-1.5 rounded-full bg-surface px-3 text-sm font-medium shadow-card" onclick={() => add(t.type)}><Icon name={t.icon} size={15} />{t.label}</button>
					{/each}
				</div>
				<div class="rounded-[28px] border border-dashed border-line p-3 {layout === 'phone' ? 'mx-auto max-w-[420px]' : ''}">
					{#if cards.length}
						<div class="grid grid-flow-row-dense gap-3" style="grid-template-columns: repeat({columns}, minmax(0, 1fr)); grid-auto-rows: minmax(104px, auto);">
							{#each cards as c, i (c.id)}
								<div
									style="grid-column: span {Math.min(c.w, columns)}; grid-row: span {c.h};"
									class="relative min-w-0 cursor-grab rounded-[24px] outline-offset-2 {selected === c.id ? 'outline-2 outline-accent' : ''} {dragging === c.id ? 'opacity-40' : ''}"
									draggable="true"
									role="button"
									tabindex="0"
									aria-label="{CARD_TYPES.find((t) => t.type === c.type)?.label} card {i + 1}"
									aria-pressed={selected === c.id}
									ondragstart={() => (dragging = c.id)}
									ondragend={() => (dragging = null)}
									ondragover={(e) => e.preventDefault()}
									ondrop={() => drop(c.id)}
									onclick={() => (selected = c.id)}
									onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && (selected = c.id)}
								>
									<DashboardCard card={c} editing />
								</div>
							{/each}
						</div>
					{:else}
						<div class="p-8 text-center text-sm text-muted">
							Add cards with the buttons above.
							{#if (layout === 'panel' ? draft.phone : draft.panel).length}
								<button class="mt-2 block w-full font-medium text-accent" onclick={copyLayout}>Start from the {layout === 'panel' ? 'phone' : 'wall panel'} layout</button>
							{/if}
						</div>
					{/if}
				</div>
				<button class="mt-6 text-sm font-medium text-alert" onclick={removeDashboard}>Delete dashboard</button>
			</div>

			<aside class="rounded-[22px] bg-surface p-4 shadow-card lg:sticky lg:top-20 lg:self-start" aria-label="Card settings">
				{#if card}
					{@const idx = cards.indexOf(card)}
					<h2 class="font-semibold">{CARD_TYPES.find((t) => t.type === card.type)?.label}</h2>
					<div class="mt-3 flex flex-col gap-3">
						{#if card.type === 'entity' || card.type === 'history' || card.type === 'camera'}
							{#key card.id}
								<EntityPicker id="card-entity" label="Device" kinds={entityKinds(card.type)} value={card.entity_id ?? ''} onchange={(e) => patchCard({ entity_id: e?.id })} />
							{/key}
						{/if}
						{#if card.type === 'scene'}
							<label class="text-sm font-medium"
								>Scene
								<select class={field} value={card.scene_id ?? ''} onchange={(e) => patchCard({ scene_id: (e.currentTarget as HTMLSelectElement).value })}>
									<option value="" disabled>Pick a scene</option>
									{#each scenes as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
								</select>
							</label>
						{/if}
						{#if card.type !== 'entity'}
							<label class="text-sm font-medium">{card.type === 'heading' ? 'Text' : 'Title (optional)'}<input class={field} maxlength="80" value={card.title ?? ''} oninput={(e) => patchCard({ title: (e.currentTarget as HTMLInputElement).value || undefined })} /></label>
						{/if}
						<div class="grid grid-cols-2 gap-3">
							<label class="text-sm font-medium"
								>Width
								<select class={field} value={card.w} onchange={(e) => patchCard({ w: Number((e.currentTarget as HTMLSelectElement).value) })}>
									{#each Array.from({ length: columns }, (_, i) => i + 1) as n (n)}<option value={n}>{n}</option>{/each}
								</select>
							</label>
							<label class="text-sm font-medium"
								>Height
								<select class={field} value={card.h} onchange={(e) => patchCard({ h: Number((e.currentTarget as HTMLSelectElement).value) })}>
									{#each [1, 2, 3, 4] as n (n)}<option value={n}>{n}</option>{/each}
								</select>
							</label>
						</div>
						<div class="flex gap-2">
							<button class="h-10 flex-1 rounded-xl bg-surface-2 text-sm font-medium disabled:opacity-40" disabled={idx === 0} onclick={() => move(card.id, idx - 1)}>Move earlier</button>
							<button class="h-10 flex-1 rounded-xl bg-surface-2 text-sm font-medium disabled:opacity-40" disabled={idx === cards.length - 1} onclick={() => move(card.id, idx + 1)}>Move later</button>
						</div>
						<button class="h-10 rounded-xl bg-surface-2 text-sm font-medium" onclick={copyToOther}>Also add to the {layout === 'phone' ? 'wall panel' : 'phone'} layout</button>
						<button class="h-10 rounded-xl bg-alert-soft text-sm font-medium text-alert" onclick={remove}>Remove card</button>
					</div>
				{:else}
					<p class="text-sm text-muted">Select a card to change it. Drag cards to reorder them. Changes are saved as a draft; people see them after you publish.</p>
				{/if}
			</aside>
		</div>
	{/if}
{/if}
