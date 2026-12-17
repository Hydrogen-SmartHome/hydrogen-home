<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import HouseEditor from './HouseEditor.svelte';
	import AddonBadge from './AddonBadge.svelte';
	import { onMount } from 'svelte';
	import { get, put } from '$lib/api';
	import { toast } from '$lib/toast.svelte';

	type Field = { key: string; label: string; kind: string; required: boolean; saved: boolean; value: string | null };
	const account = $derived(Object.values(hub.entities).find(e => e.integration === 'vesync' && e.unique_id === 'account'));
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
				if (hub.config) hub.config.sigenergy = result.some(a => a.id === 'sigenergy' && a.enabled);
				message = result.length ? '' : 'Browse the marketplace below to install your first add-on.';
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
			if (hub.config) hub.config.sigenergy = addons.some(a => a.id === 'sigenergy' && a.enabled);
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

<section class="rounded-[20px] bg-surface p-4 shadow-card sm:p-5" aria-labelledby="s-addons">
	<h3 id="s-addons" class="text-[15px] font-semibold">Installed <span class="ml-1 font-normal text-muted tabular">{addons.length || ''}</span></h3>
	{#if message}<p class="mt-2 text-sm text-muted">{message}</p>{/if}
	{#each addons as addon (addon.id)}
		<div class="border-line py-4 not-last:border-b last:pb-0">
			<div class="flex items-center gap-3">
				<AddonBadge id={addon.id} />
				<div class="min-w-0 flex-1">
					<h4 class="font-semibold [overflow-wrap:anywhere]">{addon.name}</h4>
					<p class="flex items-center gap-1.5 text-[13px] text-muted [overflow-wrap:anywhere]" aria-live="polite">
						<span class="size-2 shrink-0 rounded-full {addon.enabled ? addon.status === 'Running' ? 'bg-ok' : 'bg-orange-500' : 'bg-faint'}"></span>
						{addon.enabled ? (addon.status === 'Stopped' ? 'Starting…' : addon.status) : 'Disabled'}
					</p>
				</div>
				<div class="flex shrink-0 flex-col gap-1 lg:flex-row">
				{#if addon.fields.length && editing !== addon.id}
					<button class="h-11 rounded-full bg-accent-soft px-3 text-sm font-semibold text-accent disabled:opacity-50"
						aria-label={'Configure ' + addon.name} disabled={!!pending || !!editing} onclick={() => edit(addon)}>
						{addon.enabled ? 'Edit' : 'Set up'}
					</button>
				{/if}
				{#if !addon.fields.length || addon.enabled}
					<button class="h-11 rounded-full bg-surface-2 px-3 text-sm font-medium {addon.enabled ? 'text-alert' : 'text-accent'}"
						aria-label={(addon.enabled ? 'Disable ' : 'Enable ') + addon.name}
						disabled={!!pending} onclick={() => toggle(addon)}>
						{addon.enabled ? 'Disable' : 'Enable'}
					</button>
				{/if}
			</div>
		</div>
			<p class="mt-2 text-sm text-muted [overflow-wrap:anywhere]">{addon.id === 'homekit' ? 'Share selected devices with Apple Home and Siri.' : addon.description}</p>
		{#if addon.id === 'vesync' && addon.enabled}
			<p role="status" class="mt-2 text-sm font-medium">{account ? hub.states[account.id]?.v ?? 'Connecting…' : 'Connecting…'}</p>
		{/if}
		{#if addon.id === 'sigenergy'}
			<div class="mt-3"><HouseEditor /></div>
		{/if}
		{#if editing === addon.id}
			{#if addon.id === 'homekit'}<a class="inline-flex min-h-11 items-center text-sm font-medium text-accent" href="/settings#tokens">Manage API tokens →</a>{/if}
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
				{#if error}<p role="alert" class="text-sm text-alert">{error}</p>{/if}
				<div class="flex flex-wrap justify-end gap-2">
					<button type="button" class="h-11 px-4" disabled={!!pending} onclick={() => { editing = ''; draft = {}; }}>Cancel</button>
					<button class="h-11 rounded-full bg-accent px-5 font-medium text-accent-ink" disabled={!!pending}>
						{pending ? 'Saving…' : addon.enabled ? 'Save changes' : 'Save and enable'}
					</button>
				</div>
			</form>
		{/if}
		</div>
	{/each}
</section>
