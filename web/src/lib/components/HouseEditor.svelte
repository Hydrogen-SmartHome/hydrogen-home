<script lang="ts">
	import { get, put } from '$lib/api';
	import { defaults, type Design, type Installed } from '$lib/house';
	import HouseArt from './HouseArt.svelte';

	let picker = $state<HTMLInputElement>();
	let installed = $state<Installed | null>(null);
	let draft = $state<Design>(defaults('original', null));
	let open = $state(false);
	let busy = $state(false);
	let message = $state('');
	let line = $state(0);
	let editing = $state(false);
	const names = ['Solar', 'Home', 'Battery', 'Grid', 'Home branch', 'EV'];
	const source = $derived(draft.mode === 'photo' ? draft.image : installed ? '/api/house/house.webp' : '/assets/sigen-home.webp');

	async function edit() {
		busy = true;
		message = '';
		try {
			const [base, saved] = await Promise.all([get<Installed|null>('/house/house.json'), get<Design|null>('/house/design')]);
			installed = base;
			draft = saved ?? defaults('original', installed);
			editing = false;
			open = true;
		} catch { message = 'Could not load the house. Try again.'; }
		finally { busy = false; }
	}

	async function save() {
		busy = true;
		try {
			const reset = draft.mode === 'original' && draft.paths.every((p,i) => p === defaults('original',installed).paths[i]);
			await put('/house/design', reset ? null : draft);
			open = false;
			message = 'House saved for everyone.';
		} catch { message = 'Could not save your changes. Try again.'; }
		finally { busy = false; }
	}

	async function upload(file?: File) {
		if (!file) return;
		busy = true;
		message = '';
		try {
			if (!['image/png','image/jpeg','image/webp'].includes(file.type) || file.size > 12*1024*1024) throw Error();
			const bitmap = await createImageBitmap(file);
			const canvas = document.createElement('canvas');
			canvas.width = canvas.height = 1280;
			const k = 1280 / Math.max(bitmap.width, bitmap.height);
			const w = bitmap.width*k, h = bitmap.height*k;
			canvas.getContext('2d')!.drawImage(bitmap,(1280-w)/2,(1280-h)/2,w,h);
			bitmap.close();
			const image = canvas.toDataURL('image/webp',0.87);
			if (!image.startsWith('data:image/webp') || image.length > 1800000) throw Error();
			draft = {...defaults('photo',installed),image};
			editing = true;
			line = 0;
		} catch { message = 'Choose a smaller PNG, JPEG or WebP image up to 12 MB in a browser with WebP support.'; }
		finally { busy = false; }
	}

	function point(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const path = draft.paths[line];
		if (path.length > 990) return;
		const x = Math.round((e.clientX-r.left)*1280/r.width);
		const y = Math.round((e.clientY-r.top)*1280/r.height);
		draft.paths[line] += (path ? ' L' : 'M') + x + ' ' + y;
	}
</script>

{#if !open}
	<button class="text-accent font-medium" disabled={busy} onclick={edit}>Customize house</button>
{:else}
	<fieldset disabled={busy} class="grid min-w-0 gap-3 text-sm">
		<div class="flex flex-wrap gap-2">
			{#each ['original','builder'] as mode}
				<button aria-pressed={draft.mode===mode} onclick={()=>{
					if (draft.mode!==mode) draft=defaults(mode==='builder'?'builder':'original',installed);
				}}>{mode==='builder'?'Design a house':'Original'}</button>
			{/each}
			<button aria-pressed={draft.mode==='photo'} onclick={()=>picker?.click()}>Use picture</button>
			<input hidden type="file" accept="image/png,image/jpeg,image/webp" bind:this={picker} onchange={e=>{upload(e.currentTarget.files?.[0]);e.currentTarget.value=''}}/>
		</div>
		<div class="relative mx-auto aspect-square w-full max-w-[390px] overflow-hidden rounded-2xl bg-[#232c39]">
			{#if draft.mode==='builder'}
				<HouseArt design={draft}/>
			{:else if source}
				<img src={source} alt="Dashboard house" class="size-full object-contain"/>
			{/if}
			<svg class="absolute inset-0 size-full" viewBox="0 0 1280 1280" fill="none" stroke-linecap="round" aria-hidden="true">
				{#each draft.paths as d,i}
					{#if d}
						<path {d} stroke="#10252e" stroke-width="14"/>
						<path {d} stroke={editing && line===i?'#ffbf51':'#7cf7e1'} stroke-width="7"/>
						{#if editing && line===i}
							{@const xy = d.match(/^M([\d.]+) ([\d.]+)/)}
							{#if xy}<circle cx={xy[1]} cy={xy[2]} r="16" fill="#ffbf51"/>{/if}
						{/if}
					{/if}
				{/each}
			</svg>
			{#if editing}
				<button class="absolute inset-0 cursor-crosshair" aria-label="Add point to power line" onclick={point}></button>
			{/if}
		</div>
		{#if draft.mode==='builder'}
			<div class="grid grid-cols-2 gap-2">
				{#each ['Siding','Roof','Trim','Door','First car','Second car'] as label,i}
					<label class="flex items-center justify-between gap-1">{label}<input type="color" bind:value={draft.colors[i]}/></label>
				{/each}
				{#each ['Solar panels','Carport','First car','Second car','Warm lights'] as label,i}
					<label><input type="checkbox" bind:checked={draft.features[i]}/> {label}</label>
				{/each}
			</div>
		{/if}
		<label><input type="checkbox" bind:checked={editing}/> Edit power lines</label>
		{#if editing}
			<div class="flex flex-wrap items-center gap-2">
				<select class="bg-surface-2 rounded-lg p-2" aria-label="Power line" bind:value={line}>
					{#each names as label,i}<option value={i}>{label}</option>{/each}
				</select>
				<button onclick={()=>draft.paths[line]=''}>Clear line</button>
				<button onclick={()=>draft.paths[line]=defaults(draft.mode,installed).paths[line]}>Reset line</button>
			</div>
			<p class="text-muted">Clear a line, then tap the preview to trace a new route. Leave it empty to hide it. All lines preview here. Only active flows appear on the dashboard.</p>
		{/if}
		<div class="flex flex-wrap gap-2">
			<button class="bg-accent text-white" onclick={save}>Save house</button>
			<button onclick={()=>{open=false;message=''}}>Cancel</button>
			<button onclick={()=>{draft=defaults('original',installed);editing=false}}>Restore original</button>
		</div>
	</fieldset>
{/if}
{#if message}<p role="status" class="mt-2 text-sm">{message}</p>{/if}

<style>
	fieldset button:not(.absolute) {padding:8px 12px;border-radius:10px;font-weight:550}
	fieldset button:not(.absolute,.bg-accent) {background:var(--color-surface-2)}
	button[aria-pressed=true] {outline:2px solid var(--color-accent)}
	button:disabled {opacity:.55}
</style>
