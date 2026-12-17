<script lang="ts">
	import HouseArt from './HouseArt.svelte';
	import { originalPaths, type Design } from '$lib/house';
	let design = $state<Design|null>(null);
	import { onMount } from 'svelte';
	import { hub } from '$lib/hub.svelte';
	let {home=false}:{home?:boolean}=$props();
	let model = $state<{ credit: string; paths: string[] } | null>(null);
	onMount(() => {
		const controller = new AbortController();
		fetch('/api/house/design', { signal: controller.signal })
			.then(response => response.ok ? response.json() : null)
			.then(data => design = data)
			.catch(() => design = null);
		fetch('/api/house/house.json', { signal: controller.signal })
			.then(response => response.ok ? response.json() : null)
			.then(data => {
				if (Array.isArray(data?.paths) && data.paths.length === 6 &&
					data.paths.every((path: unknown) => typeof path === 'string')) model = data;
			})
			.catch(() => { model = null; });
		return () => controller.abort();
	});
	const devices=$derived(Object.values(hub.entities).filter(e=>e.integration==='local:sigenergy'));
	const values=$derived<Record<string,unknown>>(hub.connected ? Object.fromEntries(devices.map(e=>[e.unique_id,hub.states[e.id]?.v])) : {});
	const number=(key:string)=>typeof values[key]==='number'?values[key] as number:null;
	const label=(key:string)=>typeof values[key]==='string' && !['unknown','unavailable'].includes(String(values[key]))?String(values[key]):'—';
	const watts=(key:string)=>{
		const value=number(key);
		if(value===null)return '—';
		return Math.abs(value)<1 && value!==0 ? Math.round(Math.abs(value)*1000)+' W' : Number(Math.abs(value).toFixed(2))+' kW';
	};
	const online=$derived(['solar','grid','soc','battery'].some(k=>number(k)!==null));
	const grid=$derived(number('grid')??0);
	const battery=$derived(number('battery')??0);
	const soc=$derived(number('soc'));
	const paths=$derived([
		{d:originalPaths[0], power:number('solar')},
		{d:originalPaths[1],power:number('home')},
		{d:originalPaths[2],power:battery},
		{d:originalPaths[3],power:-grid},
		{d:originalPaths[4],power:number('home')},
		{d:originalPaths[5],power:number('ev')}
	]);
</script>

{#if home ? online : devices.length || hub.user?.is_admin}
	<section class="sigen mb-6" aria-label="Sigenergy power flow">
		<div class="scene">
			<div class="readings">
				<div><span>Solar</span><strong>{watts('solar')}</strong></div>
				<div class="text-right"><span>Home</span><strong>{watts('home')}</strong></div>
			</div>
			<div class="relative artwork">
				{#if design?.mode==='builder'}
					<HouseArt {design}/>
				{:else}
					<img width="1280" height="1280" src={design?.image || (model ? '/api/house/house.webp' : '/assets/sigen-home.webp')} onerror={() => {design=null;model=null}} alt="Home energy diagram"/>
				{/if}
				<svg class="absolute inset-0 size-full" viewBox="0 0 1280 1280" fill="none" stroke-linecap="round" aria-hidden="true">
					{#each paths as path, i}
						{@const d = design?.paths[i] ?? model?.paths[i] ?? path.d}
						{#if path.power && d && !(design?.mode==='builder' && ((i===0 && !design.features[0]) || (i===5 && !design.features[2] && !design.features[3])))}
							<path {d} stroke="#15272b" stroke-width="14" opacity=".8"/>
							<path {d} stroke="#63f5d5" stroke-width="6" opacity=".55"/>
							<path {d} stroke="#baffee" stroke-width="10" stroke-dasharray="34 92" class="flow" class:reverse={path.power<0}/>
						{/if}
					{/each}
				</svg>
			</div>
			<div class="readings">
				<div><span>Battery{battery>0?' · Charging':battery<0?' · Discharging':''}</span><strong>{watts('battery')}</strong></div>
				<div class="text-right"><span>Grid{grid>0?' · Importing':grid<0?' · Exporting':''}</span><strong>{watts('grid')}</strong></div>
			</div>
		</div>
		<div class="info">
			<header>
				<h2 class="text-2xl font-bold tracking-tight">Sigenergy</h2>
				<p class="text-sm text-[#76e6d6]">{online ? (label('status')==='—'?'Live':label('status')) : devices.length?'Readings unavailable':'Connect your system'}</p>
			</header>
			{#if model}
				<div class="text-xs text-slate-300">
					<a href="/api/house/house.glb" download="house.glb">Download original 3D house (.glb)</a>
					{model.credit}
				</div>
			{/if}
			{#if online}
				<div class="panel">
					<span>Battery level</span><strong>{soc===null?'—':soc+'%'}</strong>
					{#if soc!==null}<div class="mt-2 h-2 overflow-hidden rounded-full bg-white/15"><div class="h-full bg-[#61e4cf]" style:width={soc+'%'}></div></div>{/if}
				</div>
				<div class="panel"><span>Operating mode</span><strong>{label('mode')}</strong></div>
				{#if devices.some(e=>e.unique_id==='charger')}
					<div class="panel"><span>AC charger</span><strong>{label('charger')}{number('ev')?' · '+watts('ev'):''}</strong></div>
				{/if}
			{:else}
				<p class="text-sm text-slate-300">{devices.length?'Check the inverter and local Modbus connection.':'See live solar generation, home demand, battery level and grid exchange here.'}</p>
			{/if}
			{#if home}<a href="/energy">View energy →</a>
			{:else if hub.user?.is_admin}<a href="/settings#addons">{devices.length?'Sigenergy settings':'Set up Sigenergy'} →</a>{/if}
		</div>
	</section>
{/if}

<style>
	.sigen { display:grid; grid-template-columns:minmax(0,1.35fr) minmax(0,1fr); align-items:center; gap:4%; background:radial-gradient(ellipse at 30% 40%,#414855,transparent 65%),#161b22; color:white; padding:24px; border-radius:26px; font-variant-numeric:tabular-nums; }
	.scene {width:100%; max-width:440px; margin:auto}
	.readings,header {display:flex; justify-content:space-between; gap:8px; align-items:center}
	.artwork {margin:-6% 0}
	img {display:block; width:100%}
	span {color:#ced6e2;font-weight:500;font-size:.84rem}
	strong {display:block;font-size:clamp(1rem,2vw,1.35rem);letter-spacing:-.02em}
	.info {display:grid; gap:12px}
	.panel {background:#ffffff0e; border-radius:16px; padding:14px 18px}
	a {display:flex; align-items:center; min-height:44px; color:#76e6d6; font-weight:600}
	.flow {animation:flow 1.8s linear infinite}
	.reverse {animation-direction:reverse}
	@keyframes flow {to{stroke-dashoffset:-126}}
	@media(prefers-reduced-motion:reduce){.flow{animation:none}}
	@media(max-width:700px){
		.sigen{display:flex;flex-direction:column;align-items:stretch;gap:14px;padding:18px}
		.info{display:contents}
		header{order:-1;flex-wrap:wrap}
		.panel{display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap}
		.panel>div{width:100%}
		span{font-size:.77rem}
	}
</style>
