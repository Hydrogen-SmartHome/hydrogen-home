<script lang="ts">
	import { onMount } from 'svelte';
	import { post } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import type { Entity } from '$lib/types';

	let now = $state(Date.now());
	let pending = $state('');
	const baskets = $derived(Object.values(hub.entities).filter(e =>
		e.integration === 'vesync' && !e.hidden && e.capabilities?.field === 'status' &&
		hub.states[e.id] && hub.states[e.id].v !== 'unavailable' && !hub.states[e.id].a.hidden));
	const readings = $derived(Object.fromEntries(Object.values(hub.entities)
		.filter(e => e.integration === 'vesync').map(e => [e.unique_id,hub.states[e.id]?.v])));
	const ids = $derived([...new Set(baskets.map(e => e.capabilities.fryer))]);
	onMount(() => {
		const timer = setInterval(() => { if (baskets.length) now = Date.now(); }, 1000);
		return () => clearInterval(timer);
	});

	function clock(seconds: number) {
		return Math.floor(seconds/60) + ':' + String(seconds%60).padStart(2,'0');
	}

	async function end(entity: Entity) {
		const label = hub.states[entity.id].a.basket_name;
		if (!confirm('End cooking on ' + entity.capabilities.appliance + ' · ' + label + '?')) return;
		pending = entity.id;
		try {
			await post('/integrations/vesync/actions/end_cooking', {
				data: {id: entity.capabilities.fryer, basket: entity.capabilities.basket, whole: label === 'Whole basket'}
			});
		} catch { toast('Stop was not confirmed. Check the air fryer.', 'error'); }
		finally { pending = ''; }
	}
</script>

{#if hub.connected && !hub.offline.vesync}
	{#each ids as id}
		{@const group = baskets.filter(e => e.capabilities.fryer === id).sort((a,b)=>a.capabilities.basket-b.capabilities.basket)}
		<section class="mb-5 rounded-[22px] bg-surface p-4 shadow-card" aria-label="COSORI air fryer">
			<h2 class="font-semibold">{group[0].capabilities.appliance}</h2>
			<p class="text-xs text-muted">COSORI · {group[0].capabilities.model}</p>
			<div class="mt-3 grid gap-3 sm:grid-cols-2">
				{#each group as e (e.id)}
					{@const state = hub.states[e.id]}
					{@const key = id+'_'+e.capabilities.basket+'_'}
					{@const target = readings[key+'target']}
					{@const seconds = state.a.finish ? Math.max(0,state.a.finish-Math.floor(now/1000)) : readings[key+'remaining']}
					<div class="rounded-2xl bg-surface-2 p-4">
						<div class="flex flex-wrap justify-between gap-1 text-sm font-medium">
							<span>{state.a.basket_name}</span><span class="text-accent">{state.v}</span>
						</div>
						<p class="mt-2 text-3xl font-semibold tabular-nums">{typeof seconds === 'number' ? clock(seconds) : '—'}</p>
						{#if typeof target === 'number'}<p class="text-sm text-muted">Target {target} °C</p>{/if}
						{#if state.a.running && hub.user?.is_admin}
							<button disabled={!!pending} class="min-h-11 text-sm font-medium text-alert" onclick={()=>end(e)}>
								{pending===e.id ? 'Ending…' : 'End cooking'}
							</button>
						{/if}
					</div>
				{/each}
			</div>
		</section>
	{/each}
{/if}
