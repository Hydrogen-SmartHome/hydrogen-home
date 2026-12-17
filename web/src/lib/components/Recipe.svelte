<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import type { AutomationConfig } from '$lib/automation';
	import EntityPicker from './EntityPicker.svelte';
	let {motion,create}:{motion:boolean;create:(config:AutomationConfig)=>void}=$props();
	let sensor=$state('');
	let lights=$state<string[]>([]);
	let delay=$state(5);
	let item=$state('');
	let below=$state(10);
	function generate(event:SubmitEvent){
		event.preventDefault();
		const light=(service:string)=>({type:'call',domain:'light',service,target:{entity_id:[...lights]}});
		create(motion?{
			name:'Motion lights after sunset',mode:'restart',
			triggers:[{type:'state',entity_id:sensor,to:'on'}],
			conditions:[{type:'sun',after:'sunset',before:'sunrise'}],
			actions:[light('turn_on'),{type:'wait',entity_id:sensor,state:'off',for_s:Math.round(delay*60)},light('turn_off')]
		}:{
			name:'Restock '+item.trim(),
			triggers:[{type:'state',entity_id:sensor,below}],
			actions:[{type:'shopping',name:item.trim()}]
		});
	}
</script>
<form onsubmit={generate} class="mx-auto grid max-w-xl gap-4 rounded-3xl bg-surface p-5 shadow-card">
	<h2 class="section-title">{motion?'Motion lights after sunset':'Restock a supply'}</h2>
	<div><EntityPicker id="source" kinds={motion?['binary_sensor']:['sensor']} label={motion?'Motion sensor':'Supply sensor'} bind:value={sensor}/></div>
	{#if motion}
		{#if !hub.config?.location}<p class="text-alert">Set your home location for sunset times.</p>{/if}
		<fieldset><legend class="text-sm font-semibold">Lights</legend>
			{#each Object.values(hub.entities).filter(e=>e.kind==='light'&&!e.hidden) as e (e.id)}
				<label class="flex min-h-11 items-center gap-2"><input class="size-5" type="checkbox" bind:group={lights} value={e.id}/>{e.name}</label>
			{:else}<p>No lights connected.</p>{/each}
		</fieldset>
		<label>Minutes without motion before turning off<input type="number" min="0" max="1440" step="0.1" required bind:value={delay}/></label>
	{:else}
		<label>When the reading drops below<input type="number" required step="any" bind:value={below}/></label>
		<label>Shopping item<input maxlength="100" required bind:value={item}/></label>
	{/if}
	<button class="min-h-11 rounded-full bg-accent font-semibold text-accent-ink disabled:opacity-50" disabled={!sensor || (motion?!lights.length:!item.trim())}>Review automation</button>
</form>
<style>
	input:not([type=checkbox]){background:var(--surface-2);width:100%;height:44px;padding:0 12px;border-radius:12px;margin-top:6px}
</style>
