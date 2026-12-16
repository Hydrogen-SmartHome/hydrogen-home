<script lang="ts">
	import { page } from '$app/state';
	import { hub } from '$lib/hub.svelte';
	import { openControls } from '$lib/ui.svelte';
	import { formatNumber, roomSummary } from '$lib/format';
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
	const facts = $derived(
		[
			sum.temperature !== null ? `${sum.temperature.toFixed(1)}°` : '',
			sum.humidity !== null ? `${formatNumber(sum.humidity, '%')} humidity` : '',
			sum.lights ? `${sum.lightsOn} of ${sum.lights} lights on` : ''
		].filter(Boolean)
	);
	const lightIds = $derived(entities.filter((e) => e.kind === 'light' && hub.states[e.id]?.v !== 'unavailable').map((e) => e.id));
</script>

<svelte:head><title>{title} · Hydrogen</title></svelte:head>

<a href="/" class="-ml-1.5 inline-flex h-9 items-center gap-0.5 rounded-full pr-2 text-[17px] text-accent" aria-label="Back to all rooms">
	<Icon name="chevron-left" size={24} stroke={2.4} />Home
</a>
<div class="mb-6 flex flex-wrap items-end gap-3 pt-1">
	<div class="mr-auto min-w-0">
		<h1 class="large-title truncate">{title}</h1>
		<p class="mt-0.5 text-[15px] text-muted tabular">{facts.join(' · ')}</p>
	</div>
	{#if lightIds.length > 1}
		<button
			class="flex h-9 items-center gap-1.5 rounded-full px-4 text-[15px] font-semibold transition active:scale-95 {sum.lightsOn
				? 'bg-tile-on text-tile-on-ink shadow-[0_1px_6px_rgb(0_0_0/0.12)]'
				: 'glass text-tile-ink'}"
			onclick={() => hub.call('light', sum.lightsOn ? 'turn_off' : 'turn_on', lightIds, {}, { v: sum.lightsOn ? 'off' : 'on' })}
		>
			<Icon name="bulb" size={16} stroke={2.2} class={sum.lightsOn ? 'text-[#ffb800]' : ''} />
			{sum.lightsOn ? 'All lights off' : 'All lights on'}
		</button>
	{/if}
</div>

{#if !area && id !== 'unassigned'}
	<p class="text-muted">This room doesn't exist. <a class="text-accent underline" href="/">Back home</a></p>
{:else if !entities.length}
	<div class="glass rounded-[24px] p-8 text-center text-tile-ink">
		<p class="text-tile-muted">No devices in this room yet.</p>
		<a href="/settings#devices" class="mt-3 inline-block font-medium text-accent">Add devices</a>
	</div>
{:else}
	{#each groups as g (g.title)}
		<section class="mb-7" aria-labelledby="g-{g.title}">
			<h2 id="g-{g.title}" class="section-title mb-2.5">{g.title}</h2>
			<div class="grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-4">
				{#each g.items as e (e.id)}
					<EntityTile entity={e} onopen={openControls} />
				{/each}
			</div>
		</section>
	{/each}
{/if}
