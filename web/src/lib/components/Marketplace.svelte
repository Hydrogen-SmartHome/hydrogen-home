<script lang="ts">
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
			toast(item.name + ' installed. Enable it under Add-ons.');
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Installation failed.';
		} finally {
			pending = '';
		}
	}
</script>

<section class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="market-title">
	<div class="flex items-center justify-between gap-3">
		<h2 id="market-title" class="text-[20px] leading-6 font-bold tracking-tight">Add-on marketplace</h2>
		<button class="h-11 rounded-full bg-surface-2 px-4 text-sm font-medium" aria-expanded={open}
			onclick={() => { open = !open; if (open && !pending) load(); }}>{open ? 'Close' : 'Browse'}</button>
	</div>
	{#if open}
		{#if pending === 'loading'}<p role="status">Loading catalog…</p>{/if}
		{#if error}<p role="alert">{error} <button class="underline" onclick={load}>Retry</button></p>{/if}
		{#if catalog}
			<p class="mt-2 text-sm text-muted">
				{#if catalog.source.includes('/')}
					<a class="underline" href={'https://github.com/' + catalog.source} target="_blank" rel="noreferrer">GitHub · {catalog.source}</a>
				{:else}
					Bundled catalog · Set H2_MARKETPLACE_REPO to connect GitHub.
				{/if}
			</p>
			<input class="mt-4 h-11 w-full rounded-xl bg-surface-2 px-4" aria-label="Search add-ons" placeholder="Search add-ons" bind:value={query} />
			{#each catalog.items.filter(i => (i.name + ' ' + i.description).toLowerCase().includes(query.trim().toLowerCase())) as item (item.id)}
				<div class="mt-5 flex items-center justify-between gap-3">
					<div class="min-w-0">
						<h3 class="font-semibold">{item.name} <span class="text-sm font-normal text-muted">v{item.version}</span></h3>
						<p class="mt-1 text-sm text-muted">{item.description}</p>
						<code class="break-all text-xs text-muted">{[item.command, ...item.args].join(' ')}</code>
					</div>
					{#if installed.includes(item.id)}
						<span class="text-sm text-muted">Installed</span>
					{:else}
						<button class="h-11 shrink-0 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink" disabled={!!pending}
							onclick={() => install(item)}>{pending === item.id ? 'Installing…' : 'Install'}</button>
					{/if}
				</div>
			{:else}
				<p class="mt-4 text-sm text-muted">No matching add-ons.</p>
			{/each}
		{/if}
	{/if}
</section>
