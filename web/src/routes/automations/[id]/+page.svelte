<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get, post, put, del, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import {
		actionParts, conditionParts, triggerParts, sentence, sceneNames,
		ACTION_TEMPLATES, CONDITION_TEMPLATES, TRIGGER_TEMPLATES, STARTERS,
		type AutomationConfig, type Item, type Part, type Trace
	} from '$lib/automation';
	import { relativeTime } from '$lib/format';
	import type { IconName } from '$lib/icons';
	import Icon from '$lib/components/Icon.svelte';
	import Sheet from '$lib/components/Sheet.svelte';
	import Recipe from '$lib/components/Recipe.svelte';
	let recipe=$state<'motion'|'shopping'|null>(null);
	import ItemEditor from '$lib/components/ItemEditor.svelte';

	const id = $derived(page.params.id ?? 'new');
	const isNew = $derived(id === 'new');
	let config = $state<AutomationConfig | null>(null);
	let tab = $state<'visual' | 'code'>('visual');
	let code = $state('');
	let codeError = $state('');
	let saving = $state(false);
	let dirty = $state(false);
	let traces = $state<Trace[]>([]);
	let scenes = $state<{ id: string; name: string }[]>([]);
	let editing = $state<{ section: 'trigger' | 'condition' | 'action'; index: number } | null>(null);
	let editorOpen = $state(false);
	let adding = $state<'trigger' | 'condition' | 'action' | null>(null);
	let addOpen = $state(false);

	onMount(async () => {
		scenes = await get('/scenes').catch(() => []);
		for (const s of scenes) sceneNames[s.id] = s.name;
		if (!isNew) {
			const a = await get<{ config: AutomationConfig }>(`/automations/${id}`).catch(() => null);
			if (!a) return goto('/automations');
			config = a.config;
			loadTraces();
		}
	});

	async function loadTraces() {
		if (!isNew) traces = await get(`/automations/${id}/traces`).catch(() => []);
	}

	const lists = {
		trigger: () => config!.triggers,
		condition: () => {
			// Assign first, then read back: the assignment returns the raw array, not the reactive proxy.
			if (!config!.conditions) config!.conditions = [];
			return config!.conditions;
		},
		action: () => config!.actions
	};

	function switchTab(t: 'visual' | 'code') {
		if (t === tab || !config) return;
		if (t === 'code') {
			code = JSON.stringify($state.snapshot(config), null, 2);
			codeError = '';
			tab = 'code';
			return;
		}
		try {
			config = JSON.parse(code);
			tab = 'visual';
		} catch (e) {
			codeError = `Fix the JSON before switching back: ${(e as Error).message}`;
		}
	}

	let validateTimer: ReturnType<typeof setTimeout>;
	function onCode() {
		dirty = true;
		clearTimeout(validateTimer);
		validateTimer = setTimeout(async () => {
			let parsed: unknown;
			try {
				parsed = JSON.parse(code);
			} catch (e) {
				codeError = (e as Error).message;
				return;
			}
			const r = await post<{ ok: boolean; error?: string }>('/automations/validate', parsed);
			codeError = r.ok ? '' : (r.error ?? 'invalid');
		}, 400);
	}

	async function save() {
		if (!config) return;
		let body: AutomationConfig;
		try {
			body = tab === 'code' ? JSON.parse(code) : $state.snapshot(config);
		} catch (e) {
			codeError = (e as Error).message;
			return;
		}
		saving = true;
		try {
			if (isNew) {
				const r = await post<{ id: string }>('/automations', body);
				dirty = false;
				toast('Automation created');
				goto(`/automations/${r.id}`, { replaceState: true }).then(() => location.reload());
			} else {
				const r = await put<{ config: AutomationConfig }>(`/automations/${id}`, body);
				config = r.config;
				if (tab === 'code') code = JSON.stringify(r.config, null, 2);
				dirty = false;
				toast('Saved');
			}
		} catch (e) {
			toast(e instanceof ApiError ? e.message : 'Couldn’t save', 'error');
		} finally {
			saving = false;
		}
	}

	async function remove() {
		if (!confirm(`Delete ${config?.name}?`)) return;
		await del(`/automations/${id}`);
		goto('/automations');
	}

	async function runNow() {
		await post(`/automations/${id}/run`, { skip_conditions: true });
		setTimeout(loadTraces, 600);
		setTimeout(loadTraces, 3000);
	}

	function add(section: 'trigger' | 'condition' | 'action', make: () => Item) {
		const list = lists[section]();
		list.push(make());
		addOpen = false;
		dirty = true;
		edit(section, list.length - 1);
	}
	function edit(section: 'trigger' | 'condition' | 'action', index: number) {
		editing = { section, index };
		editorOpen = true;
	}
	function removeItem(section: 'trigger' | 'condition' | 'action', index: number) {
		lists[section]().splice(index, 1);
		dirty = true;
	}
	function move(index: number, d: number) {
		const a = config!.actions;
		const j = index + d;
		if (j < 0 || j >= a.length) return;
		[a[index], a[j]] = [a[j], a[index]];
		dirty = true;
	}

	const SECTIONS: { key: 'trigger' | 'condition' | 'action'; title: string; empty: string; parts: (i: Item) => Part[]; templates: { label: string; icon: string; make: () => Item }[] }[] = [
		{ key: 'trigger', title: 'When', empty: 'Add what starts this automation', parts: triggerParts, templates: TRIGGER_TEMPLATES },
		{ key: 'condition', title: 'Only if', empty: 'Optional: add conditions', parts: conditionParts, templates: CONDITION_TEMPLATES },
		{ key: 'action', title: 'Then', empty: 'Add what should happen', parts: actionParts, templates: ACTION_TEMPLATES }
	];
	const editingItem = $derived(editing && config ? lists[editing.section]()[editing.index] : null);
	const incomplete = (i: Item) => ('entity_id' in i && !i.entity_id) || (i.type === 'call' && ![i.target?.entity_id].flat()[0] && !i.target?.area_id) || (i.type === 'scene' && !i.scene_id);
</script>

<svelte:head><title>{config?.name ?? 'Automation'} · Hydrogen</title></svelte:head>
<svelte:window onbeforeunload={(e) => dirty && e.preventDefault()} />

<div class="mb-5 flex items-center gap-3 pt-2">
	<a href="/automations" class="grid size-10 place-items-center rounded-full bg-surface text-muted shadow-card hover:text-ink" aria-label="Back to automations"><Icon name="chevron-left" /></a>
	<h1 class="mr-auto truncate text-2xl font-semibold tracking-tight">{isNew && !config ? 'New automation' : (config?.name ?? '')}</h1>
	{#if config}
		{#if !isNew}
			<button class="grid size-10 place-items-center rounded-full text-muted hover:bg-surface hover:text-ink" aria-label="Run now" onclick={runNow}><Icon name="play" size={18} /></button>
			<button class="grid size-10 place-items-center rounded-full text-muted hover:bg-surface hover:text-alert" aria-label="Delete" onclick={remove}><Icon name="trash" size={18} /></button>
		{/if}
		<button class="h-10 rounded-full bg-accent px-5 text-sm font-semibold text-accent-ink disabled:opacity-50" disabled={saving || (!dirty && !isNew)} onclick={save}>
			{saving ? 'Saving…' : 'Save'}
		</button>
	{/if}
</div>

{#if isNew && !config && recipe}
	<button class="mb-3 h-11 text-accent" onclick={()=>recipe=null}>← All templates</button>
	<Recipe motion={recipe==='motion'} create={draft=>{config=draft;dirty=true;}}/>
{:else if isNew && !config}
	<h2 class="mb-3 section-title">Start with</h2>
	<div class="grid gap-3 sm:grid-cols-2">
		{#each STARTERS as s (s.label)}
			<button class="rounded-[24px] bg-surface p-5 text-left shadow-card transition hover:-translate-y-0.5" onclick={() => {if(s.recipe)recipe=s.recipe;else{config=s.make();dirty=true;}}}>
				<div class="font-semibold">{s.label}</div>
				<div class="mt-1 text-sm text-muted">{s.detail}</div>
			</button>
		{/each}
	</div>
{:else if config}
	<div class="mb-4 flex flex-wrap items-center gap-3">
		<input bind:value={config.name} oninput={() => (dirty = true)} aria-label="Automation name" class="h-11 min-w-0 flex-1 rounded-[12px] bg-surface px-4 text-[17px] font-semibold shadow-card outline-none focus:ring-2 focus:ring-accent" />
		<div class="flex rounded-[9px] bg-surface-3/70 p-0.5" role="tablist" aria-label="Editor">
			{#each [['visual', 'Visual'], ['code', 'Code']] as const as [t, l] (t)}
				<button role="tab" aria-selected={tab === t} class="rounded-[7px] px-5 py-1 text-[13px] font-semibold transition {tab === t ? 'bg-segment text-ink shadow-[0_3px_8px_rgb(0_0_0/0.12),0_1px_1px_rgb(0_0_0/0.04)]' : 'text-ink'}" onclick={() => switchTab(t)}>{l}</button>
			{/each}
		</div>
	</div>

	{#if tab === 'visual'}
		<p class="mb-5 rounded-full bg-accent-soft px-4 py-3 text-[15px] text-ink" aria-live="polite">{sentence(config)}</p>
		{#each SECTIONS as sec (sec.key)}
			{@const items = sec.key === 'trigger' ? config.triggers : sec.key === 'condition' ? (config.conditions ?? []) : config.actions}
			<section class="mb-5" aria-labelledby="sec-{sec.key}">
				<h2 id="sec-{sec.key}" class="mb-2 section-title">{sec.title}</h2>
				<ol class="flex flex-col gap-2">
					{#each items as item, i (i)}
						<li class="flex items-center gap-2 rounded-2xl bg-surface p-1.5 pl-4 shadow-card">
							{#if sec.key !== 'trigger' && i > 0}<span class="text-xs font-semibold text-faint uppercase">{sec.key === 'action' ? 'then' : 'and'}</span>{/if}
							{#if sec.key === 'trigger' && i > 0}<span class="text-xs font-semibold text-faint uppercase">or</span>{/if}
							<button class="min-w-0 flex-1 py-2 text-left text-[15px]" onclick={() => edit(sec.key, i)}>
								{#each sec.parts(item) as p, j (j)}{#if p.strong}<strong class="font-semibold text-accent">{p.text}</strong>{:else}{p.text}{/if}{/each}
								{#if incomplete(item)}<span class="ml-1 text-sm font-medium text-alert">· choose a device</span>{/if}
							</button>
							{#if sec.key === 'action'}
								<button class="grid size-8 place-items-center rounded-full text-faint hover:text-ink disabled:opacity-30" aria-label="Move up" disabled={i === 0} onclick={() => move(i, -1)}><Icon name="arrow-up" size={15} /></button>
								<button class="grid size-8 place-items-center rounded-full text-faint hover:text-ink disabled:opacity-30" aria-label="Move down" disabled={i === items.length - 1} onclick={() => move(i, 1)}><Icon name="arrow-down" size={15} /></button>
							{/if}
							<button class="grid size-8 place-items-center rounded-full text-faint hover:text-alert" aria-label="Remove" onclick={() => removeItem(sec.key, i)}><Icon name="x" size={15} /></button>
						</li>
					{/each}
				</ol>
				<button class="mt-2 flex h-10 items-center gap-2 rounded-full px-3 text-sm font-medium text-accent hover:bg-surface" onclick={() => ((adding = sec.key), (addOpen = true))}>
					<Icon name="plus" size={16} />{items.length ? `Add ${sec.key}` : sec.empty}
				</button>
			</section>
		{/each}
		<details class="mb-6 rounded-2xl bg-surface p-4 shadow-card">
			<summary class="cursor-pointer text-sm font-medium">If it’s triggered while still running</summary>
			<select bind:value={config.mode} onchange={() => (dirty = true)} class="mt-3 h-11 w-full rounded-xl bg-surface-2 px-3" aria-label="Run mode">
				<option value="restart">Start over (good for motion lights)</option>
				<option value="single">Ignore the new trigger</option>
				<option value="queued">Run again afterwards</option>
				<option value="parallel">Run both at once</option>
			</select>
		</details>
	{:else}
		<label for="code" class="sr-only">Automation JSON</label>
		<textarea
			id="code"
			bind:value={code}
			oninput={onCode}
			spellcheck="false"
			rows="24"
			aria-describedby="code-status"
			class="w-full rounded-2xl bg-surface p-4 font-mono text-[13px] leading-relaxed shadow-card outline-none focus:ring-2 focus:ring-accent"
		></textarea>
		<p id="code-status" class="mt-2 text-sm {codeError ? 'text-alert' : 'text-ok'}" role="status">{codeError || 'Valid'}</p>
	{/if}

	{#if !isNew}
		<section class="mt-8" aria-labelledby="runs-h">
			<div class="mb-3 flex items-center justify-between">
				<h2 id="runs-h" class="section-title">Recent runs</h2>
				<button class="text-sm text-accent" onclick={loadTraces}>Refresh</button>
			</div>
			{#each traces as t (t.id)}
				<details class="mb-2 rounded-2xl bg-surface p-4 shadow-card">
					<summary class="flex cursor-pointer items-center gap-3 text-sm">
						<span class="size-2.5 rounded-full {t.outcome === 'ok' ? 'bg-ok' : t.outcome === 'error' ? 'bg-alert' : t.outcome === 'running' ? 'bg-accent' : 'bg-surface-3'}"></span>
						<span class="font-medium capitalize">{t.outcome}</span>
						<span class="text-muted">{relativeTime(t.started)}</span>
						{#if t.error}<span class="truncate text-muted">· {t.error}</span>{/if}
					</summary>
					<ol class="mt-3 flex flex-col gap-1.5 text-sm">
						{#each t.steps as s (s.index + '-' + s.at)}
							<li class="flex gap-2">
								<Icon name={(s.ok ? 'check' : 'alert') as IconName} size={16} class={s.ok ? 'text-ok' : 'text-alert'} />
								<span class="font-mono text-[13px]">{s.action}</span>
								{#if s.detail}<span class="whitespace-pre-wrap text-muted">{s.detail}</span>{/if}
							</li>
						{:else}
							<li class="text-muted">No steps ran.</li>
						{/each}
					</ol>
				</details>
			{:else}
				<p class="text-sm text-muted">No runs yet. Use ▶ to try it.</p>
			{/each}
		</section>
	{/if}
{/if}

<Sheet bind:open={addOpen} title={adding === 'trigger' ? 'Start when…' : adding === 'condition' ? 'Only if…' : 'Then…'}>
	<div class="flex flex-col gap-2 pb-2">
		{#each SECTIONS.find((s) => s.key === adding)?.templates ?? [] as t (t.label)}
			<button class="flex items-center gap-3 rounded-2xl bg-surface-2 p-3 text-left font-medium transition hover:bg-surface-3" onclick={() => adding && add(adding, t.make)}>
				<span class="grid size-9 place-items-center rounded-xl bg-surface text-muted"><Icon name={t.icon as IconName} size={18} /></span>{t.label}
			</button>
		{/each}
	</div>
</Sheet>

{#if editing && editingItem && config}
	<Sheet bind:open={editorOpen} title={editing.section === 'trigger' ? 'Trigger' : editing.section === 'condition' ? 'Condition' : 'Action'}>
		<div class="pb-2" oninput={() => (dirty = true)} onchange={() => (dirty = true)} role="presentation">
			{#key editing.section + editing.index}
				<ItemEditor
					bind:item={() => lists[editing!.section]()[editing!.index], (v) => (lists[editing!.section]()[editing!.index] = v)}
					section={editing.section}
					{scenes}
				/>
			{/key}
			<button class="mt-5 h-11 w-full rounded-xl bg-ink font-medium text-bg" onclick={() => (editorOpen = false)}>Done</button>
		</div>
	</Sheet>
{/if}
