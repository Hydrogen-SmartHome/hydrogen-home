<script lang="ts">
	import { onMount } from 'svelte';
	import { hub } from '$lib/hub.svelte';
	import { stateLabel, unavailable } from '$lib/format';
	import { openControls } from '$lib/ui.svelte';
	import type { Entity } from '$lib/types';
	import CompareTemperatures from './CompareTemperatures.svelte';

	let { visible }: { visible: Entity[] } = $props();
	let room = $state('');
	let events = $state<{ id: string; text: string; when: string }[]>([]);
	const rooms = $derived([...new Set(visible.map(e => e.area ?? ''))]);
	const name = (id: string) => hub.areas.find(a => a.id === id)?.name ?? 'Without a room';
	const recent = $derived(events.filter(event => visible.some(e => e.id === event.id &&
		(!room || (e.area ?? '-') === room))));
	const failed = $derived(visible.filter(e => hub.offline[e.integration] || unavailable(hub.states[e.id])));
	const disconnected = $derived([...new Set(failed.filter(e => hub.offline[e.integration]).map(e => e.integration))]);

	onMount(() => hub.onChange((id, state) => {
		const e = hub.entities[id];
		if (!e || e.hidden) return;
		const action = ['light', 'switch'].includes(e.kind) && ['on', 'off'].includes(state.v)
			? 'turned ' + state.v : 'changed to ' + stateLabel(e, state);
		const when = new Date(state.c || Date.now()).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
		events = [{ id, text: e.name + ' ' + action, when }, ...events.slice(0, 99)];
	}));
</script>

<div class="mt-6 grid items-start gap-4 sm:grid-cols-2">
	<section class="min-w-0 rounded-[24px] bg-surface p-5 shadow-card">
		<h2 class="section-title">Live activity</h2>
		<select class="my-3 h-11 w-full rounded-xl bg-surface-2 px-3 text-sm" aria-label="Filter activity by room" bind:value={room}>
			<option value="">All rooms</option>
			{#each rooms as id}<option value={id || '-'}>{name(id)}</option>{/each}
		</select>
		<ul class="max-h-64 divide-y divide-line overflow-auto text-sm">
			{#each recent as event}
				<li class="flex justify-between gap-3 py-2">
					<span>{event.text}<small class="block text-muted">{name(hub.entities[event.id]?.area ?? '')}</small></span>
					<time class="shrink-0 text-muted tabular">{event.when}</time>
				</li>
			{:else}
				<li class="text-muted">Changes will appear here while Home is open.</li>
			{/each}
		</ul>
	</section>
	<section class="rounded-[24px] bg-surface p-5 text-sm shadow-card">
		<h2 class="section-title mb-3">Room health</h2>
		{#if !hub.connected}
			<p class="text-muted">Reconnecting to Hydrogen. Status may be out of date.</p>
		{:else if !failed.length}
			<p class="text-muted">{visible.length ? 'All devices are available.' : 'No devices to check.'}</p>
		{/if}
		{#each disconnected as integration}
			<p class="mb-2 font-semibold text-alert">{integration} disconnected</p>
		{/each}
		{#each rooms as id}
			{@const devices = failed.filter(e => (e.area ?? '') === id)}
			{#if devices.length}
				<h3 class="mt-3 font-semibold">{name(id)}</h3>
				{#each devices as e (e.id)}
					<button class="flex min-h-11 w-full items-center justify-between gap-2 text-left" onclick={() => openControls(e)}>
						<span>{e.name}</span>
						<span class="text-right text-accent">{hub.offline[e.integration] ? e.integration + ' offline' : 'Unavailable'} ›</span>
					</button>
				{/each}
			{/if}
		{/each}
	</section>
</div>
<CompareTemperatures {visible} />
