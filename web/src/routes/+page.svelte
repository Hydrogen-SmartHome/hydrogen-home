<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { ui } from '$lib/ui.svelte';
	import { greeting, roomSummary } from '$lib/format';
	import RoomCard from '$lib/components/RoomCard.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let floor = $state<string | null>(null);
	const areas = $derived(hub.areas.filter((a) => floor === null || a.floor_id === floor));
	const unassigned = $derived(Object.values(hub.entities).filter((e) => !e.area && !e.hidden));
	const all = $derived(roomSummary(Object.values(hub.entities), hub.states));
	let now = $state(new Date());
	$effect(() => {
		const t = setInterval(() => (now = new Date()), 15000);
		return () => clearInterval(t);
	});

	const summary = $derived.by(() => {
		const parts: string[] = [];
		parts.push(all.lightsOn ? `${all.lightsOn} ${all.lightsOn === 1 ? 'light' : 'lights'} on` : 'All lights off');
		if (all.open.length) parts.push(all.open.length === 1 ? `${all.open[0]} open` : `${all.open.length} doors or windows open`);
		if (all.unlocked) parts.push(`${all.unlocked} unlocked`);
		if (all.temperature !== null) parts.push(`${all.temperature.toFixed(1)}° inside`);
		return parts;
	});
</script>

<svelte:head><title>Home · Hydrogen</title></svelte:head>

<section class="mb-6 {ui.kiosk ? 'pt-6' : 'pt-2'}">
	{#if ui.kiosk}
		<div class="text-7xl font-semibold tracking-tight tabular">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</div>
		<div class="mt-1 text-lg text-muted">{now.toLocaleDateString([], { weekday: 'long', month: 'long', day: 'numeric' })}</div>
	{:else}
		<h1 class="text-3xl font-semibold tracking-tight sm:text-4xl">{greeting(now)}{hub.user ? `, ${hub.user.display_name}` : ''}</h1>
	{/if}
	<p class="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-muted" aria-live="polite">
		{#each summary as part, i (part)}
			<span class="{i > 0 ? "before:mr-3 before:content-['·']" : ''}">{part}</span>
		{/each}
	</p>
</section>

{#if hub.floors.length > 1}
	<div class="mb-5 flex gap-2 overflow-x-auto pb-1" role="group" aria-label="Floor">
		{#each [{ id: null, name: 'All floors' }, ...hub.floors] as f (f.id)}
			<button
				class="h-9 shrink-0 rounded-full px-4 text-sm font-medium transition {floor === f.id ? 'bg-ink text-bg' : 'bg-surface text-muted shadow-card'}"
				aria-pressed={floor === f.id}
				onclick={() => (floor = f.id)}>{f.name}</button
			>
		{/each}
	</div>
{/if}

{#if areas.length}
	<div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
		{#each areas as area (area.id)}
			<RoomCard {area} />
		{/each}
	</div>
{:else}
	<div class="rounded-[28px] bg-surface p-8 text-center shadow-card">
		<Icon name="home" size={32} class="mx-auto text-muted" />
		<h2 class="mt-3 text-lg font-semibold">No rooms yet</h2>
		<p class="mt-1 text-muted">Create rooms and put your devices in them to see them here.</p>
		<a href="/settings#rooms" class="mt-4 inline-flex h-11 items-center rounded-full bg-accent px-5 font-medium text-accent-ink">Set up rooms</a>
	</div>
{/if}

{#if unassigned.length}
	<a href="/room/unassigned" class="mt-4 flex items-center gap-3 rounded-3xl border border-dashed border-line p-4 text-muted transition hover:bg-surface">
		<Icon name="layers" />
		<span class="flex-1">{unassigned.length} {unassigned.length === 1 ? 'device' : 'devices'} without a room</span>
		<Icon name="chevron-right" size={18} />
	</a>
{/if}
