<script lang="ts">
	import { onMount } from 'svelte';
	import { get, put } from '$lib/api';
	import { toast } from '$lib/toast.svelte';

	type Field = { key: string; label: string; kind: string; required: boolean; saved: boolean; value: string | null };
	let editing = $state('');
	let draft = $state<Record<string, string>>({});
	let error = $state('');
	type Addon = { fields: Field[]; id: string; name: string; description: string; enabled: boolean; status: string };
	let addons = $state<Addon[]>([]);
	let pending = $state('');
	let message = $state('Loading add-ons…');
	let revision = 0;

	onMount(() => {
		async function refresh() {
			if (pending) return;
			const current = ++revision;
			try {
				const result = await get<Addon[]>('/addons');
				if (current !== revision) return;
				addons = result;
				message = result.length ? '' : 'No add-ons installed. Install an add-on folder with an addon.json file and restart Hydrogen.';
			} catch {
				if (current === revision) message = 'Could not refresh add-ons. Retrying…';
			}
		}
		refresh();
		const timer = setInterval(refresh, 4000);
		return () => clearInterval(timer);
	});

	function edit(addon: Addon) {
		editing = addon.id;
		error = '';
		draft = Object.fromEntries(addon.fields.map(f => [f.key, f.value ?? '']));
	}

	async function toggle(addon: Addon, save = false) {
		pending = addon.id;
		revision++;
		try {
			addons = await put<Addon[]>('/addons/' + addon.id, save ? { enabled: true, values: draft } : { enabled: !addon.enabled });
			message = '';
			if (editing === addon.id) {
				editing = '';
				draft = {};
			}
		} catch (e) {
			if (save && e instanceof Error) {
				error = e.message;
				return;
			}
			toast('Could not update ' + addon.name, 'error');
		} finally {
			pending = '';
		}
	}
</script>

<section class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="s-addons">
	<h2 id="s-addons" class="text-[20px] leading-6 font-bold tracking-tight">Add-ons</h2>
	{#if message}<p class="mt-2 text-sm text-muted">{message}</p>{/if}
	{#each addons as addon (addon.id)}
		<div class="mt-4 flex items-center justify-between gap-4">
			<div class="min-w-0">
				<h3 class="font-semibold">{addon.name}</h3>
				<p class="mt-1 text-sm text-muted">{addon.description}</p>
				<p class="mt-2 text-sm font-medium" aria-live="polite">
					{addon.enabled ? (addon.status === 'Stopped' ? 'Starting…' : addon.status) : 'Disabled'}
				</p>
			</div>
			<div class="flex shrink-0 flex-col gap-2">
				{#if addon.fields.length && editing !== addon.id}
					<button class="h-11 rounded-full bg-surface-2 px-4 text-sm font-medium"
						aria-label={'Configure ' + addon.name} disabled={!!pending || !!editing} onclick={() => edit(addon)}>
						{addon.enabled ? 'Edit' : 'Set up'}
					</button>
				{/if}
				{#if !addon.fields.length || addon.enabled}
					<button class="h-11 rounded-full bg-surface-2 px-4 text-sm font-medium"
						aria-label={(addon.enabled ? 'Disable ' : 'Enable ') + addon.name}
						disabled={!!pending} onclick={() => toggle(addon)}>
						{addon.enabled ? 'Disable' : 'Enable'}
					</button>
				{/if}
			</div>
		</div>
		{#if editing === addon.id}
			<form class="mt-4 grid gap-3" onsubmit={(e) => { e.preventDefault(); toggle(addon, true); }}>
				{#each addon.fields as field (field.key)}
					<label class="grid min-w-0 gap-1 text-sm font-medium">
						{field.label}
						<input type={field.kind} bind:value={draft[field.key]}
							class="h-11 min-w-0 rounded-xl bg-surface-2 px-3 text-base outline-none focus:ring-2 focus:ring-accent"
							required={field.required && !(field.kind === 'password' && field.saved)}
							autocomplete={field.kind === 'password' ? 'new-password' : 'off'}
							placeholder={field.kind === 'password' && field.saved ? 'Saved · leave blank to keep' : field.kind === 'url' ? 'https://server.example.com' : ''}
							disabled={!!pending} />
					</label>
				{/each}
				{#if error}<p role="alert" class="text-sm text-red-500">{error}</p>{/if}
				<div class="flex justify-end gap-2">
					<button type="button" class="h-11 px-4" disabled={!!pending} onclick={() => { editing = ''; draft = {}; }}>Cancel</button>
					<button class="h-11 rounded-full bg-accent px-5 font-medium text-accent-ink" disabled={!!pending}>
						{pending ? 'Saving…' : addon.enabled ? 'Save changes' : 'Save and enable'}
					</button>
				</div>
			</form>
		{/if}
	{/each}
</section>
