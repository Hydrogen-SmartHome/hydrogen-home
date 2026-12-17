<script lang="ts">
	import { onMount } from 'svelte';
	import { hub } from '$lib/hub.svelte';
	import { get, post, put, del } from '$lib/api';
	import { stateLabel } from '$lib/format';
	import type { Entity } from '$lib/types';
	import Icon from '$lib/components/Icon.svelte';
	import HelperForm from '$lib/components/HelperForm.svelte';

	type Item = {id:number;name:string;done:boolean};
	let items = $state<Item[]>([]);
	let item = $state('');
	let now = $state(Date.now());
	let error = $state('');
	let syncing = $state(false);
	let busy = $state(false);
	let creating = $state(false);
	let editing = $state<Entity>();
	let form:HTMLDivElement;

	let revision = 0;
	const admin = $derived(hub.user?.is_admin);
	const helpers = $derived(Object.values(hub.entities).filter(e=>e.integration==='local:helpers'));
	const types: Record<string,string> = {group:'Group',schedule:'Weekly schedule',timer:'Timer',calculation:'Calculated sensor'};

	async function refresh(){
		const request = ++revision;
		try {
			const list = await get<Item[]>('/shopping');
			if(request===revision){items=list;syncing=false;}
		} catch { if(request===revision) syncing=true; }
	}
	onMount(()=>{
		refresh();
		const clock=setInterval(()=>now=Date.now(),1000);
		const poll=setInterval(()=>{if(!busy && !document.hidden) refresh();},3000);
		document.addEventListener('visibilitychange',refresh);
		return ()=>{clearInterval(clock);clearInterval(poll);document.removeEventListener('visibilitychange',refresh);};
	});

	async function run(fn:()=>Promise<unknown>){
		if(busy)return;
		busy=true;error='';
		try{await fn();await refresh();}
		catch(e){error=e instanceof Error?e.message:'Could not save changes';}
		finally{busy=false;}
	}
	function countdown(e:Entity,time:number){
		const c=e.capabilities.clock;
		if(typeof c==='string')return c;
		const seconds=Math.max(0,Math.ceil((c.paused ?? c.running-time)/1000));
		return seconds===0?'Finished':Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0')+(c.paused?' paused':'');
	}
	async function update(id:string,action:string){
		await post('/helpers/'+id+'/'+action);
		await hub.refreshRegistry();
	}
</script>

<svelte:head><title>Household · Hydrogen</title></svelte:head>
<a class="inline-flex h-11 items-center gap-1 text-accent" href="/"><Icon name="chevron-left" size={16}/>Home</a>
<h1 class="large-title mb-6">Household</h1>
{#if error}<p role="alert" class="mb-4 text-alert">{error}</p>{/if}
<div class="grid items-start gap-5 lg:grid-cols-[3fr_2fr]">
	<section class="min-w-0">
		<div class="mb-4 flex items-center justify-between">
			<h2 class="section-title">Helpers</h2>
			{#if admin}<button class="min-h-11 rounded-full bg-accent-soft px-4 text-sm font-semibold text-accent" onclick={()=>{editing=undefined;creating=!creating;}}>{creating?'Close':'New helper'}</button>{/if}
		</div>
		<div bind:this={form} class="min-w-0 scroll-mt-24">
			{#if creating}
				{#key editing?.id}<HelperForm initial={editing} ondone={()=>{creating=false;editing=undefined;}}/>{/key}
			{/if}
		</div>
		{#each helpers as e (e.id)}
			{@const c=e.capabilities}
			{@const state=hub.states[e.id]}
			<article class="mb-3 rounded-3xl bg-surface p-5 shadow-card">
				<div class="flex items-start justify-between gap-2">
					<div class="min-w-0">
						<p class="text-sm text-muted">{types[c.type]}</p>
						<h3 class="break-words text-lg font-semibold">{e.name}</h3>
					</div>
					<strong class="tabular">{c.type==='timer'?countdown(e,now):stateLabel(e,state)}</strong>
				</div>
				{#if c.members}
					<p class="mt-1 text-sm text-muted">{c.operation ?? (c.all?'All on':'Any on')} · {c.members.map((id:string)=>hub.entities[id]?.name??id).join(c.operation==='difference'?' − ':', ')}</p>
				{/if}
				{#if c.type==='schedule'}
					<div class="mt-3 grid grid-cols-7 gap-1 text-center text-xs">
						{#each ['Mon','Tue','Wed','Thu','Fri','Sat','Sun'] as day,i}
							<div>{day}<div class="relative mt-1 h-20 rounded bg-surface-2">
								{#each c.blocks as block}
									{#if i===block.day}<div class="absolute inset-x-0 bg-accent" style:top={block.start/14.4+'%'} style:height={(block.end-block.start)/14.4+'%'}></div>{/if}
								{/each}
							</div></div>
						{/each}
					</div>
					<p class="mt-2 text-sm text-muted">{hub.config?.location?.timezone ?? 'Server time'} · Use as an on/off condition in Automations.</p>
				{/if}
				<div class="mt-3 flex flex-wrap items-center gap-2">
					{#if c.type==='group'}
						{#each ['on','off'] as mode}
							<button class="min-h-11 rounded-full bg-accent-soft px-4 text-sm font-semibold text-accent" disabled={busy} onclick={()=>run(()=>hub.call('switch','turn_'+mode,e.id))}>Turn {mode}</button>
						{/each}
					{:else if c.type==='timer'}
						{@const running=c.clock.running>now}
						{#each running || c.clock.paused ? [running?'pause':'resume','extend','cancel'] : ['start'] as action}
							<button class="min-h-11 rounded-full bg-accent-soft px-4 text-sm font-semibold text-accent capitalize" disabled={busy} onclick={()=>run(()=>update(e.id,action))}>{action==='extend'?'+1 min':action==='start'?'Restart':action}</button>
						{/each}
					{/if}
					{#if admin}
						<div class="ml-auto flex items-center">
						{#if c.type!=='timer'}
							<button class="min-h-11 px-3 text-accent" onclick={()=>{editing=e;creating=true;form.scrollIntoView();}}>Edit</button>
						{/if}
						<button class="grid size-11 place-items-center text-muted" aria-label={'Remove '+e.name} disabled={busy}
							onclick={()=>{if(confirm('Remove '+e.name+'? Automations using it will need updating.'))run(async()=>{await del('/helpers/'+e.id);await hub.refreshRegistry();});}}>
							<Icon name="trash" size={17}/>
						</button></div>
					{/if}
				</div>
			</article>
		{:else}
			{#if !creating}
			<article class="mb-3 rounded-3xl bg-surface p-5 shadow-card">Group lights and switches, set a weekly schedule, start a timer or combine sensor readings.</article>{/if}
		{/each}
		<a class="inline-flex h-11 items-center text-accent" href="/automations">Open automations →</a>
	</section>
	<section class="min-w-0">
		<h2 class="section-title mb-4 flex h-11 items-center">Shopping list</h2>
		<article class="mb-3 rounded-3xl bg-surface p-5 shadow-card">
			<form class="flex gap-2" onsubmit={event=>{event.preventDefault();run(async()=>{await post('/shopping',{name:item});item='';});}}>
				<input class="h-11 min-w-0 flex-1 rounded-xl bg-surface-2 px-3" aria-label="Shopping item" placeholder="Add an item" bind:value={item} maxlength="160" disabled={busy} required/>
				<button class="min-h-11 rounded-full bg-accent-soft px-4 text-sm font-semibold text-accent" disabled={busy||!item.trim()}>Add</button>
			</form>
			{#if syncing}<p role="status" class="mt-3 text-alert">Couldn’t sync. Retrying…</p>{/if}
			{#each items as row (row.id)}
				<div class="mt-2 flex items-center border-b border-line">
					<label class="flex min-h-12 min-w-0 flex-1 items-center gap-3 break-all" class:line-through={row.done}>
						<input type="checkbox" class="size-5 shrink-0" checked={row.done} disabled={busy} onchange={event=>{
							const done=event.currentTarget.checked;
							row.done=done;
							run(async()=>{try{await put('/shopping/'+row.id,{done});}catch(e){row.done=!done;throw e;}});
						}}/>{row.name}
					</label>
					<button class="grid size-11 place-items-center text-muted" aria-label={'Delete '+row.name} disabled={busy} onclick={()=>run(()=>put('/shopping/'+row.id,{remove:true}))}><Icon name="trash" size={16}/></button>
				</div>
			{:else}
				<p class="mt-4 text-sm text-muted">Items you add here are shared with everyone in your home.</p>
			{/each}
		</article>
	</section>
</div>
