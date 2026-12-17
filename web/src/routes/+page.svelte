<script lang="ts">
	import EditableCard from '$lib/components/EditableCard.svelte';
	import { toast } from '$lib/toast.svelte';
	import HomeEditor from '$lib/components/HomeEditor.svelte';
	import { emptyLayout, ordered, readLayout, reordered, sections } from '$lib/homeLayout';
	import Fryers from '$lib/components/Fryers.svelte';
	import SigenHouse from "$lib/components/SigenHouse.svelte";
	import { people } from '$lib/people.svelte';
	import { hub } from '$lib/hub.svelte';
	import EntityTile from '$lib/components/EntityTile.svelte';
	import { ui, openControls } from '$lib/ui.svelte';
	import { greeting, roomSummary } from '$lib/format';
	import HomeShortcuts from '$lib/components/HomeShortcuts.svelte';
	import HomeInsights from '$lib/components/HomeInsights.svelte';
	import Horizon from '$lib/components/Horizon.svelte';
	import type { Entity } from '$lib/types';
	import RoomCard from '$lib/components/RoomCard.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import type { IconName } from '$lib/icons';

	let floor = $state<string | null>(null);
	const areas = $derived(hub.areas.filter((a) => floor === null || a.floor_id === floor));
	const unassigned = $derived(Object.values(hub.entities).filter((e) => !e.area && !e.hidden));
	const visible = $derived(Object.values(hub.entities).filter(e => !e.hidden && (floor === null || areas.some(a => a.id === e.area))));
	const all = $derived(roomSummary(visible, hub.states));
	const storageKey = $derived('h2.home.layout.' + hub.user?.id);
	let layout = $state(emptyLayout());
	let editing = $state(false);
	let pins = $state<string[]>([]);
	let previous = $state(emptyLayout());
	let previousPins = $state<string[]>([]);
	const pinKey = $derived('h2.favorites.' + hub.user?.id);
	$effect(() => {
		layout = readLayout(storageKey);
		try {
			const stored = JSON.parse(localStorage.getItem(pinKey) ?? '[]');
			if (Array.isArray(stored)) pins = stored.filter(id => typeof id === 'string');
		} catch { pins = []; }
	});
	const removed = $derived.by(() => {
		const labels = new Map([
			...Object.entries(sections).map(([id,label]) => ['sections:'+id,label] as const),
			...hub.areas.map(a => ['rooms:'+a.id,a.name] as const),
			...previousPins.map(id => ['pins:'+id,hub.entities[id]?.name] as const)
		]);
		return [...layout.hidden,...previousPins.filter(id => !pins.includes(id)).map(id => 'pins:'+id)]
			.map(key => ({key,label:labels.get(key) ?? ''})).filter(item => item.label);
	});
	function begin() {
		previous = $state.snapshot(layout);
		previousPins = [...pins];
		query = category = '';
		floor = null;
		editing = true;
	}
	function restore(key:string) {
		if (key.startsWith('pins:')) pins.push(key.slice(5));
		else layout.hidden = layout.hidden.filter(k => k !== key);
	}
	function cancel() {
		layout = previous;
		pins = [...previousPins];
		editing = false;
	}
	function save() {
		try {
			localStorage.setItem(storageKey,JSON.stringify(layout));
			localStorage.setItem(pinKey,JSON.stringify(pins));
		} catch { toast('Changes will only last until you leave Home.', 'error'); }
		editing = false;
	}
	function move(group:'sections'|'rooms', from:string, to:string) {
		const ids = group === 'sections' ? order : ordered(layout.rooms,hub.areas.map(a=>a.id));
		layout[group] = reordered(ids,from,to);
	}
	const roomCards = $derived.by(() => {
		const byId = new Map(areas.map(a => [a.id, a]));
		return ordered(layout.rooms, [...byId.keys()])
			.filter(id => !layout.hidden.includes('rooms:' + id)).map(id => byId.get(id)!);
	});
	const order = $derived(ordered(layout.sections, Object.keys(sections)));
	let category = $state('');
	function matches(e: Entity) {
		const state = hub.states[e.id]?.v;
		switch (category) {
			case 'Climate': return e.kind === 'climate' || ['temperature','humidity'].includes(e.device_class ?? '');
			case 'Lights': return e.kind === 'light';
			case 'Open': return e.kind === 'binary_sensor' && state === 'on' && ['door','garage_door','window','opening'].includes(e.device_class ?? '');
			case 'Security': return e.kind === 'lock';
			default: return true;
		}
	}
	let query = $state('');
	const term = $derived(query.trim().toLowerCase());
	const results = $derived.by(() => {
		const rooms = areas.map(({ id, name }) => ({ id, name, devices: hub.entitiesIn(id) }));
		if (floor === null) rooms.push({ id: 'unassigned', name: 'Without a room', devices: unassigned });
		return rooms.map(({ id, name, devices }) => ({
			id, name,
			devices: devices.filter((e) => matches(e) && [name, e.name, e.kind.replaceAll('_', ' ')]
				.some((value) => value.toLowerCase().includes(term)))
		})).filter((room) => room.devices.length);
	});
	let now = $state(new Date());
	$effect(() => {
		const t = setInterval(() => (now = new Date()), 15000);
		return () => clearInterval(t);
	});

	// Status pills under the title, like the Home app's category buttons.
	const summary = $derived.by(() => {
		const parts: { icon: IconName; label: string; value: string; tone?: 'warm' | 'alert' }[] = [];
		if (all.temperature !== null || category === 'Climate') parts.push({ icon: 'thermometer', label: 'Climate', value: `${all.temperature?.toFixed(1) ?? "–"}°` });
		if (all.lights || category === 'Lights') parts.push({ icon: 'bulb', label: 'Lights', value: all.lightsOn ? `${all.lightsOn} on` : 'All off', tone: all.lightsOn ? 'warm' : undefined });
		if (all.open.length || category === 'Open') parts.push({ icon: 'window', label: 'Open', value: all.open.length === 1 ? all.open[0] : `${all.open.length} doors or windows`, tone: 'alert' });
		if (all.unlocked || category === 'Security') parts.push({ icon: 'unlock', label: 'Security', value: `${all.unlocked} unlocked`, tone: 'alert' });
		return parts;
	});
</script>

<svelte:head><title>Home · Hydrogen</title></svelte:head>

<section class="dashboard-marker relative isolate mb-7 flex min-h-56 flex-col items-start justify-center overflow-hidden rounded-[28px] p-5 sm:p-8">
	<Horizon />
	{#if !ui.kiosk && !editing}
		<button class="chrome absolute top-4 right-4 flex h-10 items-center gap-1.5 rounded-full px-3 text-sm font-semibold text-tile-ink" aria-label="Edit dashboard" onclick={begin}>
			<Icon name="pencil" size={16}/><span class="hidden sm:inline">Edit</span>
		</button>
	{/if}
	{#if ui.kiosk}
		<div class="text-[88px] leading-none font-semibold tracking-tight tabular">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</div>
		<div class="mt-2 text-xl font-medium text-muted">{now.toLocaleDateString([], { weekday: 'long', month: 'long', day: 'numeric' })}</div>
	{:else}
		<p class="mb-1 pr-12 text-sm font-semibold opacity-75 sm:pr-24">{now.toLocaleDateString([], {weekday:'long', month:'long', day:'numeric'})}</p>
		<h1 class="max-w-[85%] text-[clamp(1.75rem,4vw,2.65rem)] leading-tight font-bold tracking-tight [overflow-wrap:anywhere]">{greeting(now)}{people.current ? `, ${people.current.name}` : hub.user ? `, ${hub.user.display_name}` : ''}</h1>
	{/if}
	{#if people.current && people.enabled}
		<button class="chrome mt-3 flex h-8 items-center rounded-full px-3.5 text-[13px] font-semibold text-tile-ink transition active:scale-95" onclick={() => people.reset()}>Not {people.current.name}?</button>
	{/if}
	<div class="mt-5 flex max-w-full flex-wrap gap-2" aria-live="polite">
		{#each summary as part (part.label)}
			<button disabled={editing} aria-pressed={category === part.label} onclick={() => category = category === part.label ? '' : part.label}
				class="chrome flex text-left transition active:scale-95 aria-pressed:ring-2 aria-pressed:ring-accent min-h-[3.25rem] shrink-0 items-center gap-2.5 rounded-[18px] py-2 pr-4 pl-2.5 text-tile-ink">
				<span
					class="grid size-8 place-items-center rounded-full {part.tone === 'warm' ? 'bg-[#ffb800] text-white' : part.tone === 'alert' ? 'bg-[#ff3b30] text-white' : 'bg-tile-glyph text-tile-muted'}"
				>
					<Icon name={part.icon} size={16} stroke={2.2} />
				</span>
				<span class="leading-tight">
					<span class="block text-[13px] font-semibold">{part.label}</span>
					<span class="block text-[12px] text-tile-muted tabular">{part.value}</span>
				</span>
			</button>
		{/each}
	</div>
</section>

{#if editing}
	<HomeEditor {save} {cancel} {removed} {restore} reset={() => { layout = emptyLayout(); pins = [...previousPins]; }}/>
{/if}
{#if !editing && hub.floors.length > 1}
	<div class="mb-5 flex gap-2 overflow-x-auto pb-1" role="group" aria-label="Floor">
		{#each [{ id: null, name: 'All floors' }, ...hub.floors] as f (f.id)}
			<button
				class="h-11 shrink-0 rounded-full px-3.5 text-[13px] font-semibold transition {floor === f.id ? 'bg-tile-on text-tile-on-ink shadow-[0_1px_6px_rgb(0_0_0/0.12)]' : 'glass text-tile-ink'}"
				aria-pressed={floor === f.id}
				onclick={() => { floor = f.id; category = ""; }}>{f.name}</button
			>
		{/each}
	</div>
{/if}

{#snippet roomSection()}
<div class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h2 class="text-2xl font-bold tracking-tight">{category || (term ? 'Results' : layout.hidden.includes('sections:rooms') ? 'Devices' : 'Rooms')}</h2>
{#if !editing && (visible.length || query)}
	<label class="flex min-w-0 flex-1 items-center bg-surface shadow-card sm:max-w-80 gap-2 rounded-2xl px-4 text-tile-ink focus-within:ring-2 focus-within:ring-accent">
		<Icon name="search" size={18} />
		<input type="search" bind:value={query} placeholder="Search devices"
			aria-label="Search devices"
			class="h-11 min-w-0 flex-1 bg-transparent outline-none placeholder:text-tile-muted" />
	</label>
{/if}

</div>
{#if term || category}
	{#each results as room (room.id)}
		<h2 class="section-title mb-3"><a href="/room/{room.id}">{room.name}</a></h2>
		<div class="mb-5 grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-4">
			{#each room.devices as entity (entity.id)}
				<EntityTile {entity} onopen={openControls} />
			{/each}
		</div>
	{:else}
		<p role="status" class="py-6 text-center text-muted">No matching devices{floor === null ? '' : ' on this floor'}.</p>
	{/each}
{:else if layout.hidden.includes('sections:rooms') || (areas.length && !roomCards.length)}
	<p class="text-sm text-muted">Room cards are hidden. Search for a device or edit the dashboard to show them.</p>
{:else if roomCards.length}

	<div class="grid grid-cols-1 {editing ? 'gap-x-4 gap-y-8 mt-7' : 'gap-4'} sm:grid-cols-2 {roomCards.length > 4 || roomCards.length === 3 ? 'lg:grid-cols-3' : ''}">
		{#each roomCards as area (area.id)}
			<EditableCard group="rooms" id={area.id} label={area.name} {editing}
				move={(a,b) => move('rooms',a,b)} remove={() => layout.hidden.push('rooms:'+area.id)}>
				<RoomCard {area} />
			</EditableCard>
		{/each}
	</div>
{:else}
	<div inert={editing} class="glass rounded-[24px] p-8 text-center text-tile-ink">
		<Icon name="home" size={32} class="mx-auto text-muted" />
		<h2 class="mt-3 text-lg font-semibold">No rooms yet</h2>
		<p class="mt-1 text-muted">Create rooms and put your devices in them to see them here.</p>
		<a href="/settings#rooms" class="mt-4 inline-flex h-11 items-center rounded-full bg-accent px-5 font-medium text-accent-ink">Set up rooms</a>
	</div>
{/if}

{#if !editing && !term && !category && floor === null && unassigned.length && !layout.hidden.includes('sections:rooms')}
	<a href="/room/unassigned" class="glass mt-3 flex items-center gap-3 rounded-[20px] p-4 text-tile-ink transition active:scale-[0.99]">
		<Icon name="layers" />
		<span class="flex-1">{unassigned.length} {unassigned.length === 1 ? 'device' : 'devices'} without a room</span>
		<Icon name="chevron-right" size={18} />
	</a>
{/if}
{/snippet}

{#each order as section (section)}
	{#if !layout.hidden.includes('sections:' + section)}
		<EditableCard group="sections" id={section} label={sections[section as keyof typeof sections]} {editing}
			nested={section === 'rooms' || section === 'shortcuts'}
			move={(a,b) => move('sections',a,b)} remove={() => layout.hidden.push('sections:'+section)}>
		{#if section === 'rooms'}
			{@render roomSection()}
		{:else if section === 'fryers' && !term && !category && floor === null}
			<Fryers />
		{:else if section === 'energy' && hub.config?.sigenergy && !term && !category && floor === null}
			<SigenHouse home />
		{:else if section === 'household'}
			<a href="/household" class="mb-5 flex min-h-14 items-center gap-3 rounded-2xl bg-surface px-4 shadow-card">
				<Icon name="layers" class="text-accent" /><span class="font-semibold">Household</span>
				<span class="ml-auto text-right text-sm text-muted">Helpers &amp; shopping list</span><Icon name="chevron-right" size={16}/>
			</a>
		{:else if section === 'shortcuts'}
			<HomeShortcuts {visible} bind:pins dashboardEditing={editing} />
		{:else if section === 'insights'}
			<HomeInsights {visible} />
		{/if}
		</EditableCard>
	{:else if !editing && section === 'rooms' && (visible.length || term || category)}
		{@render roomSection()}
	{/if}
{/each}

<style>
	:global(.wallpaper:has(main .dashboard-marker)) { --wallpaper: var(--bg); }
</style>
