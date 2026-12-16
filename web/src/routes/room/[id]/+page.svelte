<script lang="ts">
	import { page } from '$app/state';
	import { hub } from '$lib/hub.svelte';
	import { openControls } from '$lib/ui.svelte';
	import { areaIcon, formatNumber, roomSummary } from '$lib/format';
	import type { Entity, Kind } from '$lib/types';
	import EntityTile from '$lib/components/EntityTile.svelte';
	import Icon from '$lib/components/Icon.svelte';

	const id = $derived(page.params.id ?? '');
	const area = $derived(hub.areas.find((a) => a.id === id) ?? null);
	const entities = $derived(id === 'unassigned' ? Object.values(hub.entities).filter((e) => !e.area && !e.hidden) : hub.entitiesIn(id));
	const sum = $derived(roomSummary(entities, hub.states));
	const title = $derived(area?.name ?? (id === 'unassigned' ? 'Without a room' : 'Room'));

	const GROUPS: { title: string; match: (e: Entity) => boolean }[] = [
		{ title: 'Lights', match: (e) => e.kind === 'light' },
		{ title: 'Climate', match: (e) => e.kind === 'climate' || (e.kind === 'sensor' && ['temperature', 'humidity'].includes(e.device_class ?? '')) },
		{ title: 'Blinds', match: (e) => e.kind === 'cover' },
		{ title: 'Security', match: (e) => e.kind === 'lock' || e.kind === 'camera' || e.kind === 'binary_sensor' },
		{ title: 'Media', match: (e) => e.kind === 'media_player' },
		{ title: 'Plugs & switches', match: (e) => e.kind === 'switch' },
		{ title: 'Sensors', match: (e) => (['sensor'] as Kind[]).includes(e.kind) }
	];
	const groups = $derived.by(() => {
		const used = new Set<string>();
		return GROUPS.map((g) => {
			const items = entities.filter((e) => !used.has(e.id) && g.match(e));
			items.forEach((e) => used.add(e.id));
			return { title: g.title, items };
		}).filter((g) => g.items.length);
	});
	const lightIds = $derived(entities.filter((e) => e.kind === 'light' && hub.states[e.id]?.v !== 'unavailable').map((e) => e.id));
</script>

<svelte:head><title>{title} · Hydrogen</title></svelte:head>

<div class="mb-6 flex flex-wrap items-center gap-3 pt-2">
	<a href="/" class="grid size-10 place-items-center rounded-full bg-surface text-muted shadow-card transition hover:text-ink" aria-label="Back to all rooms">
		<Icon name="chevron-left" />
	</a>
	<span class="grid size-11 place-items-center rounded-2xl bg-surface text-muted shadow-card"><Icon name={areaIcon(title, area?.icon)} size={22} /></span>
	<div class="mr-auto min-w-0">
		<h1 class="truncate text-2xl font-semibold tracking-tight sm:text-3xl">{title}</h1>
		<p class="text-sm text-muted tabular">
			{#if sum.temperature !== null}{sum.temperature.toFixed(1)}°{/if}
			{#if sum.humidity !== null} · {formatNumber(sum.humidity, '%')}{/if}
			{#if sum.lights} · {sum.lightsOn} of {sum.lights} lights on{/if}
		</p>
	</div>
	{#if lightIds.length > 1}
		<button
			class="h-10 rounded-full px-4 text-sm font-medium transition {sum.lightsOn ? 'bg-warm-soft text-warm-ink' : 'bg-surface text-muted shadow-card'}"
			onclick={() => hub.call('light', sum.lightsOn ? 'turn_off' : 'turn_on', lightIds, {}, { v: sum.lightsOn ? 'off' : 'on' })}
		>
			{sum.lightsOn ? 'All lights off' : 'All lights on'}
		</button>
	{/if}
</div>

{#if !area && id !== 'unassigned'}
	<p class="text-muted">This room doesn't exist. <a class="text-accent underline" href="/">Back home</a></p>
{:else if !entities.length}
	<div class="rounded-[28px] bg-surface p-8 text-center shadow-card">
		<p class="text-muted">No devices in this room yet.</p>
		<a href="/settings#devices" class="mt-3 inline-block font-medium text-accent">Add devices</a>
	</div>
{:else}
	{#each groups as g (g.title)}
		<section class="mb-7" aria-labelledby="g-{g.title}">
			<h2 id="g-{g.title}" class="mb-3 text-sm font-semibold tracking-wide text-muted uppercase">{g.title}</h2>
			<div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4">
				{#each g.items as e (e.id)}
					<EntityTile entity={e} onopen={openControls} />
				{/each}
			</div>
		</section>
	{/each}
{/if}
