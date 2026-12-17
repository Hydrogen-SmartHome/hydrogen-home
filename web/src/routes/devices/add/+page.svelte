<script lang="ts">
	import { onMount } from 'svelte';
	import { post } from '$lib/api';
	import { hub } from '$lib/hub.svelte';

	type Network = {
		channel: number | null;
		permit_until: number | null;
		joining: { ieee: string; stage: string }[];
	};

	const actions = '/integrations/zigbee/actions/';
	let network = $state<Network>();
	let error = $state('');
	let starting = $state(false);
	let checking = $state(false);
	let now = $state(Date.now());
	let initial = $state<string[]>([]);
	const added = $derived(hub.devices.filter(d => d.integration === 'zigbee' && !initial.includes(d.id)));
	const remaining = $derived(Math.max(0, Math.ceil(((network?.permit_until ?? 0) - now) / 1000)));

	async function check() {
		if (checking || starting) return;
		checking = true;
		try {
			const { result } = await post<{ result: Network }>(actions + 'status', { timeout_s: 5 });
			network = result;
			error = '';
		} catch (e) {
			error = e instanceof Error ? e.message : 'Could not reach Zigbee.';
			network = undefined;
		} finally {
			checking = false;
		}
	}

	async function start() {
		starting = true;
		error = '';
		try {
			const { result } = await post<{ result: { until: number } }>(actions + 'permit_join', {
				data: { seconds: 180 }
			});
			if (network) network.permit_until = result.until;
		} catch (e) {
			error = e instanceof Error ? e.message : 'Could not start pairing.';
		} finally {
			starting = false;
		}
	}

	onMount(() => {
		if (!hub.user?.is_admin) return;
		initial = hub.devices.map(d => d.id);
		void check();
		const timer = setInterval(() => {
			now = Date.now();
			if (network && (remaining || network.joining.length)) void check();
		}, 1500);
		return () => clearInterval(timer);
	});
</script>

<svelte:head><title>Add devices · Hydrogen</title></svelte:head>

<div class="mx-auto max-w-xl space-y-5 px-5 py-8">
	<a href="/settings#devices" class="font-medium text-accent">← Devices</a>
	<h1 class="text-3xl font-bold">Add devices</h1>
	{#if hub.user?.is_admin}
		<section class="space-y-4 rounded-2xl bg-surface p-5 shadow-card">
			<h2 class="text-xl font-semibold">Zigbee</h2>
			{#if network}
				{#if remaining}
					<p class="font-medium">Pairing open · {remaining}s left</p>
					<p>Put your device in pairing mode and keep it near the coordinator.</p>
				{:else}
					<p>Allow new devices to join your Zigbee network{network.channel ? ' on channel ' + network.channel : ''} for three minutes.</p>
					<button class="rounded-xl bg-accent px-4 py-2 font-medium text-white" disabled={starting || checking} onclick={start}>
						{starting ? 'Starting…' : 'Start pairing'}
					</button>
				{/if}
				{#each network.joining as device (device.ieee)}
					<p>{device.stage === 'joined' ? 'Joined' : 'Reading device details'} · {device.ieee}</p>
				{/each}
			{:else if checking}
				<p>Checking coordinator…</p>
			{:else}
				<p>Connect your coordinator and enable Zigbee in <a class="text-accent" href="/settings#addons">Add-ons</a>.</p>
				<button class="font-medium text-accent" onclick={check}>Try again</button>
			{/if}
			{#if error}<p role="alert">{error}</p>{/if}
		</section>
		<div aria-live="polite">
			{#each added as device (device.id)}
				<p class="py-2 font-medium">Added {device.name}</p>
			{/each}
			{#if added.length}<a href="/settings#devices" class="text-accent">Assign devices to rooms</a>{/if}
		</div>
	{:else}
		<p>Ask an administrator to pair new devices.</p>
	{/if}
</div>
