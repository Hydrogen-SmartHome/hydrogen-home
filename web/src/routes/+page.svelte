<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import EntityTile from '$lib/components/EntityTile.svelte';
	import { ui, openControls } from '$lib/ui.svelte';
	import { greeting, roomSummary } from '$lib/format';
	import RoomCard from '$lib/components/RoomCard.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import type { IconName } from '$lib/icons';

	let floor = $state<string | null>(null);
	const areas = $derived(hub.areas.filter((a) => floor === null || a.floor_id === floor));
	const unassigned = $derived(Object.values(hub.entities).filter((e) => !e.area && !e.hidden));
	const all = $derived(roomSummary(Object.values(hub.entities), hub.states));
	let query = $state('');
	const term = $derived(query.trim().toLowerCase());
	const results = $derived.by(() => {
		const rooms = areas.map(({ id, name }) => ({ id, name, devices: hub.entitiesIn(id) }));
		if (floor === null) rooms.push({ id: 'unassigned', name: 'Without a room', devices: unassigned });
		return rooms.map(({ id, name, devices }) => ({
			id, name,
			devices: devices.filter((e) => [name, e.name, e.kind.replaceAll('_', ' ')]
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
		if (all.temperature !== null) parts.push({ icon: 'thermometer', label: 'Climate', value: `${all.temperature.toFixed(1)}°` });
		parts.push({ icon: 'bulb', label: 'Lights', value: all.lightsOn ? `${all.lightsOn} on` : 'All off', tone: all.lightsOn ? 'warm' : undefined });
		if (all.open.length) parts.push({ icon: 'window', label: 'Open', value: all.open.length === 1 ? all.open[0] : `${all.open.length} doors or windows`, tone: 'alert' });
		if (all.unlocked) parts.push({ icon: 'unlock', label: 'Security', value: `${all.unlocked} unlocked`, tone: 'alert' });
		return parts;
	});
</script>

<svelte:head><title>Home · Hydrogen</title></svelte:head>

<section class="mb-6 {ui.kiosk ? 'pt-8' : 'pt-3'}">
	{#if ui.kiosk}
		<div class="text-[88px] leading-none font-semibold tracking-tight tabular">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</div>
		<div class="mt-2 text-xl font-medium text-muted">{now.toLocaleDateString([], { weekday: 'long', month: 'long', day: 'numeric' })}</div>
	{:else}
		<h1 class="large-title">{greeting(now)}{hub.user ? `, ${hub.user.display_name}` : ''}</h1>
	{/if}
	<p class="mt-4 flex gap-2 overflow-x-auto pb-1 [scrollbar-width:none]" aria-live="polite">
		{#each summary as part (part.label)}
			<span class="glass flex h-[3.25rem] shrink-0 items-center gap-2.5 rounded-[18px] py-2 pr-4 pl-2.5 text-tile-ink">
				<span
					class="grid size-8 place-items-center rounded-full {part.tone === 'warm' ? 'bg-[#ffb800] text-white' : part.tone === 'alert' ? 'bg-[#ff3b30] text-white' : 'bg-tile-glyph text-tile-muted'}"
				>
					<Icon name={part.icon} size={16} stroke={2.2} />
				</span>
				<span class="leading-tight">
					<span class="block text-[13px] font-semibold">{part.label}</span>
					<span class="block text-[12px] text-tile-muted tabular">{part.value}</span>
				</span>
			</span>
		{/each}
	</p>
</section>

{#if hub.floors.length > 1}
	<div class="mb-5 flex gap-2 overflow-x-auto pb-1" role="group" aria-label="Floor">
		{#each [{ id: null, name: 'All floors' }, ...hub.floors] as f (f.id)}
			<button
				class="h-8 shrink-0 rounded-full px-3.5 text-[13px] font-semibold transition {floor === f.id ? 'bg-tile-on text-tile-on-ink shadow-[0_1px_6px_rgb(0_0_0/0.12)]' : 'glass text-tile-ink'}"
				aria-pressed={floor === f.id}
				onclick={() => (floor = f.id)}>{f.name}</button
			>
		{/each}
	</div>
{/if}

{#if Object.values(hub.entities).some((e) => !e.hidden) || query}
	<label class="glass mb-5 flex items-center gap-2 rounded-2xl px-4 text-tile-ink focus-within:ring-2 focus-within:ring-accent">
		<Icon name="search" size={18} />
		<input type="search" bind:value={query} placeholder="Search devices by name, type or room"
			aria-label="Search devices by name, type or room"
			class="h-12 min-w-0 flex-1 bg-transparent outline-none placeholder:text-tile-muted" />
	</label>
{/if}

{#if term}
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
{:else if areas.length}
	<h2 class="section-title mb-3">Rooms</h2>
	<div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
		{#each areas as area (area.id)}
			<RoomCard {area} />
		{/each}
	</div>
{:else}
	<div class="glass rounded-[24px] p-8 text-center text-tile-ink">
		<Icon name="home" size={32} class="mx-auto text-muted" />
		<h2 class="mt-3 text-lg font-semibold">No rooms yet</h2>
		<p class="mt-1 text-muted">Create rooms and put your devices in them to see them here.</p>
		<a href="/settings#rooms" class="mt-4 inline-flex h-11 items-center rounded-full bg-accent px-5 font-medium text-accent-ink">Set up rooms</a>
	</div>
{/if}

{#if !term && unassigned.length}
	<a href="/room/unassigned" class="glass mt-3 flex items-center gap-3 rounded-[20px] p-4 text-tile-ink transition active:scale-[0.99]">
		<Icon name="layers" />
		<span class="flex-1">{unassigned.length} {unassigned.length === 1 ? 'device' : 'devices'} without a room</span>
		<Icon name="chevron-right" size={18} />
	</a>
{/if}
