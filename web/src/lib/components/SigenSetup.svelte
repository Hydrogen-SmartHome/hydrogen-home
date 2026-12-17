<script lang="ts">
	import { onMount } from 'svelte';
	import { get, put } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import Icon from './Icon.svelte';

	type Config = {host:string; port:number; charger:number|null; enabled:boolean};
	let config = $state<Config|null>(null);
	let host = $state('');
	let port = $state(502);
	let charger = $state<number | undefined>();
	let open = $state(false);
	let busy = $state(false);
	let ready = $state(false);
	let error = $state('');
	const meter = $derived(Object.values(hub.entities).find(e=>e.integration==='local:sigenergy' && e.unique_id==='solar'));
	const online = $derived(hub.connected && meter && typeof hub.states[meter.id]?.v==='number');

	async function load() {
		error='';
		try {
			config=await get('/sigenergy');
			ready=true;
		} catch { error='Could not load Sigenergy settings.'; }
	}
	onMount(()=>{load();});

	function edit(){
		host=config?.host ?? '';
		port=config?.port ?? 502;
		charger=config?.charger ?? undefined;
		error='';
		open=!open;
	}
	async function save(enabled:boolean){
		busy=true;
		error='';
		try{
			config=await put('/sigenergy',enabled ? {host:host.trim(), port, charger:charger??null, enabled} : {...config,enabled});
			open=false;
			await hub.refreshRegistry();
		} catch(e){ error=e instanceof Error?e.message:'Could not save settings.'; }
		finally { busy=false; }
	}
</script>

<section class="rounded-[20px] bg-surface p-4 shadow-card sm:p-5" aria-label="Sigenergy">
	<div class="flex items-center gap-3">
		<span class="grid size-9 place-items-center rounded-[10px] bg-[#087e75] text-white"><Icon name="zap"/></span>
		<div class="flex-1">
			<h3 class="font-semibold">Sigenergy</h3>
			<p class="text-sm text-muted">{!ready?'Loading…':config?.enabled?(online?'Connected':'Waiting for readings'):config?'Disabled':'Local energy monitor'}</p>
		</div>
		<button class="min-h-11 rounded-full bg-accent-soft px-4 font-medium text-accent" disabled={busy||!ready} onclick={edit}>{open?'Cancel':config?'Edit':'Set up'}</button>
	</div>
	{#if open}
		<form class="mt-4 grid gap-4" onsubmit={e=>{e.preventDefault();save(true);}}>
			<p class="text-sm text-muted">Enable Modbus TCP on your Sigenergy system. Hydrogen reads plant 247 over your local network and never changes inverter settings.</p>
			<label>Inverter IP address<input required placeholder="192.168.1.50" bind:value={host} pattern={'[0-9]+([.][0-9]+){3}'} /></label>
			<label>Modbus TCP port<input required type="number" min="1" max="65535" bind:value={port}/></label>
			<label>AC charger unit ID (optional)<input type="number" min="1" max="246" bind:value={charger} placeholder="1–246"/></label>
			<div class="flex flex-wrap justify-end gap-3">
				{#if config?.enabled}<button type="button" class="min-h-11 px-3 text-alert" disabled={busy} onclick={()=>save(false)}>Disable</button>{/if}
				<button class="min-h-11 rounded-full bg-accent px-4 font-semibold text-accent-ink" disabled={busy}>{busy?'Checking…':'Test and connect'}</button>
			</div>
		</form>
	{:else if config?.enabled}
		<a class="mt-2 inline-flex min-h-11 items-center text-accent" href="/energy">View energy flow →</a>
	{/if}
	{#if error}<p class="mt-3 text-sm text-alert" role="alert">{error} {#if !ready}<button onclick={load}>Retry</button>{/if}</p>{/if}
</section>
<style>
	label { font-size:.875rem; font-weight:500; }
	input { display:block; margin-top:5px; background:var(--surface-2); height:44px; border-radius:12px; padding:0 12px; width:100%; font-size:1rem; }
</style>
