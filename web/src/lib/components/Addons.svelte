<script lang="ts">
	import { onMount } from 'svelte';
	import { get, put } from '$lib/api';
	import { toast } from '$lib/toast.svelte';

	type Addon = { id: string; name: string; description: string; enabled: boolean; status: string };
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

	async function toggle(addon: Addon) {
		pending = addon.id;
		revision++;
		try {
			addons = await put<Addon[]>('/addons/' + addon.id, { enabled: !addon.enabled });
			message = '';
		} catch {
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
			<button class="h-11 shrink-0 rounded-full bg-surface-2 px-4 text-sm font-medium"
				aria-label={(addon.enabled ? 'Disable ' : 'Enable ') + addon.name}
				disabled={!!pending} onclick={() => toggle(addon)}>
				{pending === addon.id ? 'Saving…' : addon.enabled ? 'Disable' : 'Enable'}
			</button>
		</div>
	{/each}
</section>
