<script lang="ts">
	import AddonBadge from './AddonBadge.svelte';
	import Icon from './Icon.svelte';
	import { get, post, ApiError } from '$lib/api';
	import { toast } from '$lib/toast.svelte';

	type Item = { id: string; name: string; version: string; description: string; command: string; args: string[] };
	type Catalog = { source: string; digest: string; items: Item[] };
	let catalog = $state<Catalog>();
	let installed = $state<string[]>([]);
	let pending = $state('');
	let error = $state('');
	let query = $state('');
	let open = $state(false);

	async function load() {
		pending = 'loading';
		error = '';
		try {
			const [data, local] = await Promise.all([get<Catalog>('/marketplace'), get<Item[]>('/addons')]);
			catalog = data;
			installed = local.map(a => a.id);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the marketplace.';
		} finally {
			pending = '';
		}
	}

	async function install(item: Item) {
		if (!catalog || !confirm('Install ' + item.name + ' from ' + catalog.source + '? When enabled, this code runs with Hydrogen’s system permissions. Only install code you trust.')) return;
		pending = item.id;
		error = '';
		try {
			const local = await post<Item[]>('/marketplace/' + item.id, { digest: catalog.digest });
			installed = local.map(a => a.id);
			toast(item.name + ' installed. Find it under Installed.');
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Installation failed.';
		} finally {
			pending = '';
		}
	}
</script>

<section class="rounded-[20px] bg-surface p-4 shadow-card sm:p-5" aria-labelledby="market-title">
	<div class="flex items-center justify-between gap-3">
		<h3 id="market-title" class="text-[15px] font-semibold">Add-on marketplace</h3>
		<button class="h-11 rounded-full bg-accent-soft px-4 text-sm font-semibold text-accent" aria-expanded={open}
			onclick={() => { open = !open; if (open && !pending) load(); }}>{open ? 'Close' : 'Browse'}</button>
	</div>
	{#if open}
		{#if pending === 'loading'}<p role="status">Loading catalog…</p>{/if}
		{#if error}<p role="alert">{error} <button class="underline" onclick={load}>Retry</button></p>{/if}
		{#if catalog}
			<p class="mt-2 text-sm text-muted">
				{#if catalog.source.includes('/')}
					<a class="underline [overflow-wrap:anywhere]" href={'https://github.com/' + catalog.source} target="_blank" rel="noreferrer">GitHub · {catalog.source}</a>
				{:else}
					Offline catalog · Bundled with Hydrogen
				{/if}
			</p>
			<label class="mt-4 flex h-11 items-center gap-2 rounded-xl bg-surface-2 px-3 text-muted focus-within:ring-2 focus-within:ring-accent">
				<Icon name="search" size={17} />
				<input type="search" class="min-w-0 flex-1 bg-transparent text-ink outline-none" aria-label="Search add-ons" placeholder="Search add-ons" bind:value={query} />
			</label>
			{#each catalog.items.filter(i => (i.name + ' ' + i.description).toLowerCase().includes(query.trim().toLowerCase())) as item (item.id)}
				<div class="border-line py-4 not-last:border-b last:pb-0">
					<div class="flex items-center gap-3">
						<AddonBadge id={item.id} />
						<div class="min-w-0 flex-1 [overflow-wrap:anywhere]">
							<h4 class="font-semibold">{item.name}</h4>
							<p class="text-[13px] text-muted">Version {item.version}</p>
						</div>
						{#if installed.includes(item.id)}
							<span class="text-sm text-muted">Installed</span>
						{:else}
							<button class="h-11 rounded-full bg-accent px-3 text-sm font-medium text-accent-ink disabled:opacity-60" disabled={!!pending}
								aria-label={'Install ' + item.name} onclick={() => install(item)}>{pending === item.id ? 'Installing…' : 'Install'}</button>
						{/if}
					</div>
					<p class="mt-2 text-sm text-muted [overflow-wrap:anywhere]">{item.description}</p>
					<details class="mt-1 text-[13px] text-muted">
						<summary class="cursor-pointer py-2">Startup command</summary>
						<code class="break-all">{[item.command, ...item.args].join(' ')}</code>
					</details>
				</div>
			{:else}
				<p class="mt-4 text-sm text-muted">No matching add-ons.</p>
			{/each}
		{/if}
	{/if}
</section>
