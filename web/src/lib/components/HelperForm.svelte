<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { post } from '$lib/api';
	import { stateLabel } from '$lib/format';

	import type { Entity } from '$lib/types';
	import { onMount } from 'svelte';
	let {ondone,initial}:{ondone:()=>void;initial?:Entity}=$props();
	onMount(()=>{
		if(!initial)return;
		const c=initial.capabilities;
		name=initial.name;
		type=c.type;
		members=[...(c.members??[])];
		all=c.all??false;
		operation=c.operation??'average';
		for(const b of c.blocks??[]) slots.fill(true,b.day*48+b.start/30,b.day*48+b.end/30);
	});
	let type=$state('group');
	let name=$state('');
	let members=$state<string[]>([]);
	let all=$state(false);
	let operation=$state('average');
	let minutes=$state(10);
	let busy=$state(false);
	let error=$state('');
	let slots=$state<boolean[]>(Array(336).fill(false));
	let mouse=false;
	let paint=$state<boolean|null>(null);
	const days=['Monday','Tuesday','Wednesday','Thursday','Friday','Saturday','Sunday'];
	const options=$derived(Object.values(hub.entities).filter(e=>e.integration!=='local:helpers' && !e.hidden &&
		(type==='group'?['light','switch'].includes(e.kind):e.kind==='sensor' && typeof hub.states[e.id]?.v==='number')));
	function time(i:number){return String(Math.floor(i/2)).padStart(2,'0')+ (i%2?':30':':00');}
	function blocks(){
		const list=[];
		for(let day=0;day<7;day++){
			for(let i=0;i<48;i++){
				if(!slots[day*48+i])continue;
				const start=i;
				while(i<47 && slots[day*48+i+1])i++;
				list.push({day,start:start*30,end:(i+1)*30});
			}
		}
		return list;
	}
	async function save(event:SubmitEvent){
		event.preventDefault();
		busy=true;error='';
		try{
			const config=type==='timer'?{seconds:Math.round(minutes*60)}:type==='schedule'?{blocks:blocks()}:type==='group'?{members,all}:{members,operation};
			await post('/helpers',{id:initial?.id,type,name,...config});
			await hub.refreshRegistry();
			ondone();
		}catch(e){error=e instanceof Error?e.message:'Could not save';}
		finally{busy=false;}
	}
</script>
<svelte:window onpointerup={()=>paint=null} onpointercancel={()=>paint=null} onblur={()=>paint=null}/>
<form class="mb-5 grid min-w-0 gap-4 rounded-3xl bg-surface p-5 shadow-card" onsubmit={save}>
	<label>Helper type
		<select disabled={!!initial} bind:value={type} onchange={()=>{members=[];error='';}}>
			<option value="group">Device group</option>
			<option value="schedule">Weekly schedule</option>
			<option value="timer">Countdown timer</option>
			<option value="calculation">Calculated sensor</option>
		</select>
	</label>
	<label>Name<input bind:value={name} maxlength="100" required/></label>
	{#if type==='timer'}
		<label>Minutes<input type="number" min="0.1" max="10080" step="0.1" required bind:value={minutes}/></label>
		<p class="text-sm text-muted">To switch off a fan, create an automation triggered when this timer becomes finished.</p>
	{:else if type==='schedule'}
		<p class="text-sm text-muted">Select half-hour blocks in {hub.config?.location?.timezone ?? 'server time'}. Tap or drag to add or clear time.</p>
		<div class="max-h-80 select-none overflow-auto rounded-xl border border-line">
			<div class="grid min-w-[355px] grid-cols-[54px_repeat(7,1fr)] gap-px bg-line text-center text-xs">
				<div class="sticky top-0 bg-surface"></div>
				{#each days as day}<div class="sticky top-0 bg-surface py-3 font-semibold">{day.slice(0,3)}</div>{/each}
				{#each Array(48) as _,i}
					<div class="bg-surface py-3">{time(i)}</div>
					{#each days as day,d}
						{@const k=d*48+i}
						<button type="button" class={slots[k]?'bg-accent text-accent-ink':'bg-surface-2'} aria-label={day+' '+time(i)} aria-pressed={slots[k]}
							onpointerdown={e=>{mouse=e.pointerType==='mouse';if(mouse && e.button===0){paint=!slots[k];slots[k]=paint;}}}
							onpointerenter={()=>{if(paint!==null)slots[k]=paint;}}
							onclick={e=>{if(!e.detail || !mouse)slots[k]=!slots[k];}}>
							{slots[k]?'✓':''}
						</button>
					{/each}
				{/each}
			</div>
		</div>
		{#each blocks() as b}<p class="text-sm">{days[b.day]} · {time(b.start/30)}–{time(b.end/30)}</p>{/each}
	{:else}
		{#if type==='group'}
			<label>Show the group as on when
				<select bind:value={all}><option value={false}>Any member is on</option><option value={true}>Every member is on</option></select>
			</label>
		{:else}
			<label>Calculation<select bind:value={operation}><option value="average">Average</option><option value="sum">Sum</option><option value="difference">Difference</option></select></label>
			<p class="text-sm text-muted">Choose numeric readings with matching units.</p>
		{/if}
		<fieldset class="max-h-60 overflow-auto">
			<legend class="text-sm font-semibold">Select at least two devices</legend>
			{#each options as e (e.id)}
				<label class="flex min-h-11 items-center gap-2"><input type="checkbox" class="size-5" value={e.id} checked={members.includes(e.id)}
					onchange={event=>members=event.currentTarget.checked?[...members,e.id]:members.filter(id=>id!==e.id)}/>
					{e.name} <span class="ml-auto text-sm text-muted">{stateLabel(e,hub.states[e.id])}</span>
				</label>
			{:else}<p class="mt-2 text-sm text-muted">No compatible devices available.</p>{/each}
		</fieldset>
		{#if type==='calculation' && operation==='difference'}
			<p>{members.map(id=>hub.entities[id]?.name).join(' − ') || 'Select the first reading, then the one to subtract.'}</p>
			{#if members.length===2}<button type="button" class="text-accent" onclick={()=>members=[...members].reverse()}>Swap inputs</button>{/if}
		{/if}
	{/if}
	{#if error}<p role="alert" class="text-alert">{error}</p>{/if}
	<button class="min-h-11 rounded-full bg-accent font-semibold text-accent-ink" disabled={busy}>{initial?'Save changes':type==='timer'?'Start timer':'Create helper'}</button>
</form>
<style>
	label { font-size:.875rem; font-weight:500; }
	select,input:not([type=checkbox]) { margin-top:4px; display:block; height:44px; width:100%; border-radius:12px; background:var(--surface-2); padding:0 12px; font-size:1rem; }
</style>
