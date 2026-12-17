<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post, put, del, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { sentence, sceneNames, type Summary } from '$lib/automation';
	import { relativeTime } from '$lib/format';
	import Icon from '$lib/components/Icon.svelte';
	import Sheet from '$lib/components/Sheet.svelte';

	interface Scene {
		id: string;
		name: string;
		entities: Record<string, unknown>;
	}

	let autos = $state<Summary[]>([]);
	let scenes = $state<Scene[]>([]);
	let loaded = $state(false);
	let creatingScene = $state(false);
	let sceneName = $state('');
	let picked = $state<string[]>([]);
	const admin = $derived(hub.user?.is_admin ?? false);

	async function load() {
		[autos, scenes] = await Promise.all([get<Summary[]>('/automations'), get<Scene[]>('/scenes')]);
		for (const s of scenes) sceneNames[s.id] = s.name;
		loaded = true;
	}
	onMount(() => {
		load();
		const t = setInterval(load, 15000);
		return () => clearInterval(t);
	});

	async function toggle(a: Summary) {
		const enabled = a.config.enabled === false;
		a.config.enabled = enabled;
		try {
			await put(`/automations/${a.id}`, $state.snapshot(a.config));
		} catch (e) {
			a.config.enabled = !enabled;
			toast(e instanceof ApiError ? e.message : 'Couldn’t save', 'error');
		}
	}
	async function run(a: Summary) {
		await post(`/automations/${a.id}/run`, { skip_conditions: true });
		toast(`${a.config.name} is running`);
		setTimeout(load, 800);
	}
	async function applyScene(s: Scene) {
		const r = await post<{ results: { ok: boolean }[] }>(`/scenes/${s.id}/apply`, { transition: 1 });
		const bad = r.results.filter((x) => !x.ok).length;
		toast(bad ? `${s.name}: ${bad} device${bad > 1 ? 's' : ''} didn’t respond` : `${s.name} on`, bad ? 'error' : 'info');
	}
	async function createScene(e: SubmitEvent) {
		e.preventDefault();
		try {
			await post('/scenes', { name: sceneName, entity_ids: picked });
			creatingScene = false;
			sceneName = '';
			picked = [];
			await load();
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t create the scene', 'error');
		}
	}
	async function deleteScene(s: Scene) {
		if (!confirm(`Delete scene ${s.name}?`)) return;
		await del(`/scenes/${s.id}`);
		await load();
	}
	const controllable = $derived(
		hub.areas
			.map((a) => ({ area: a.name, list: hub.entitiesIn(a.id).filter((e) => ['light', 'switch', 'cover', 'climate', 'media_player', 'lock'].includes(e.kind)) }))
			.filter((g) => g.list.length)
	);
</script>

<svelte:head><title>Automations · Hydrogen</title></svelte:head>

<div class="mb-6 flex items-center gap-3 pt-2">
	<h1 class="mr-auto large-title">Automations</h1>
	{#if admin}
		<a href="/automations/new" class="flex h-10 items-center gap-1.5 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink"><Icon name="plus" size={16} />New</a>
	{/if}
</div>

<a href="/household" class="mb-5 inline-flex min-h-11 items-center text-accent">Groups, schedules, timers and shopping →</a>
<section class="mb-8" aria-labelledby="scenes-h">
	<div class="mb-3 flex items-center justify-between">
		<h2 id="scenes-h" class="section-title">Scenes</h2>
		{#if admin}<button class="text-sm font-medium text-accent" onclick={() => (creatingScene = true)}>New scene</button>{/if}
	</div>
	<div class="flex flex-wrap gap-2">
		{#each scenes as s (s.id)}
			<div class="group flex h-11 items-center rounded-full bg-surface shadow-card">
				<button class="flex h-full items-center gap-2 rounded-full pr-2 pl-4 font-medium" onclick={() => applyScene(s)} aria-label="Activate {s.name}">
					<Icon name="palette" size={17} class="text-warm" />{s.name}
				</button>
				{#if admin}
					<button class="mr-1 grid size-8 place-items-center rounded-full text-faint hover:text-alert" aria-label="Delete scene {s.name}" onclick={() => deleteScene(s)}><Icon name="x" size={14} /></button>
				{/if}
			</div>
		{:else}
			<p class="text-sm text-muted">{loaded ? 'Save how a room looks right now, and bring it back with one tap.' : ''}</p>
		{/each}
	</div>
</section>

<section aria-label="Automations" class="flex flex-col gap-3">
	{#each autos as a (a.id)}
		{@const on = a.config.enabled !== false}
		<article class="flex items-start gap-4 rounded-[22px] bg-surface p-4 shadow-card {on ? '' : 'opacity-70'}">
			<span class="grid size-11 shrink-0 place-items-center rounded-2xl {on ? 'bg-accent-soft text-accent' : 'bg-surface-2 text-muted'}"><Icon name="bot" size={20} /></span>
			<div class="min-w-0 flex-1">
				<h3 class="font-semibold"><a href="/automations/{a.id}" class="hover:underline">{a.config.name}</a></h3>
				<p class="mt-0.5 text-sm text-muted">{sentence(a.config)}</p>
				<p class="mt-2 text-xs text-faint">
					{a.running ? 'Running now' : a.last_triggered ? `Last ran ${relativeTime(a.last_triggered)}` : 'Hasn’t run yet'}
				</p>
			</div>
			<div class="flex shrink-0 items-center gap-1">
				<button class="grid size-9 place-items-center rounded-full text-muted hover:bg-surface-2 hover:text-ink" aria-label="Run {a.config.name} now" onclick={() => run(a)}><Icon name="play" size={16} /></button>
				{#if admin}
					<button
						role="switch"
						aria-checked={on}
						aria-label="{a.config.name} enabled"
						class="relative h-[31px] w-[51px] shrink-0 rounded-full transition-colors duration-200 {on ? 'bg-switch' : 'bg-surface-3'}"
						onclick={() => toggle(a)}
					>
						<span class="absolute top-[2px] size-[27px] rounded-full bg-white shadow-[0_3px_8px_rgb(0_0_0/0.15),0_3px_1px_rgb(0_0_0/0.06)] transition-[left] duration-200 ease-out-soft {on ? 'left-[22px]' : 'left-[2px]'}"></span>
					</button>
				{/if}
			</div>
		</article>
	{:else}
		{#if loaded}
			<div class="rounded-[28px] bg-surface p-8 text-center shadow-card">
				<Icon name="bot" size={32} class="mx-auto text-muted" />
				<h2 class="mt-3 text-lg font-semibold">Let your home do the work</h2>
				<p class="mt-1 text-muted">Lights that follow you, blinds that open with the sun, a nudge when a window stays open.</p>
				{#if admin}<a href="/automations/new" class="mt-4 inline-flex h-11 items-center rounded-full bg-accent px-5 font-medium text-accent-ink">Create an automation</a>{/if}
			</div>
		{/if}
	{/each}
</section>

<Sheet bind:open={creatingScene} title="New scene" subtitle="Saves how these devices are right now" wide>
	<form onsubmit={createScene} class="flex flex-col gap-4 pb-2">
		<label class="text-sm font-medium">Name<input bind:value={sceneName} required placeholder="Movie night" class="mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3" /></label>
		{#each controllable as g (g.area)}
			<fieldset>
				<legend class="mb-1.5 text-sm font-medium text-muted">{g.area}</legend>
				<div class="flex flex-wrap gap-2">
					{#each g.list as e (e.id)}
						<label class="flex h-10 cursor-pointer items-center gap-2 rounded-full px-3 text-sm has-[:checked]:bg-ink has-[:checked]:text-bg {picked.includes(e.id) ? '' : 'bg-surface-2'}">
							<input type="checkbox" class="sr-only" value={e.id} bind:group={picked} />{e.name}
						</label>
					{/each}
				</div>
			</fieldset>
		{/each}
		<button disabled={!picked.length || !sceneName.trim()} class="h-12 rounded-full bg-accent font-semibold text-accent-ink disabled:opacity-50">Save scene with {picked.length} device{picked.length === 1 ? '' : 's'}</button>
	</form>
</Sheet>
