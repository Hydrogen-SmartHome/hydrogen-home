<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { get, post, put, patch, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { areaIcon } from '$lib/format';
	import Icon from '$lib/components/Icon.svelte';

	const STEPS = ['Account', 'Location', 'Devices', 'Rooms'] as const;
	let step = $state(0);
	let error = $state('');
	let busy = $state(false);

	// Step 1
	let displayName = $state('');
	let username = $state('');
	let password = $state('');
	let confirm = $state('');
	// Step 2
	let homeName = $state('Home');
	let lat = $state<number | null>(null);
	let lon = $state<number | null>(null);
	let units = $state<'metric' | 'imperial'>(Intl.NumberFormat().resolvedOptions().locale === 'en-US' ? 'imperial' : 'metric');
	let locating = $state(false);
	// Step 4
	const SUGGESTED = ['Living Room', 'Kitchen', 'Bedroom', 'Bathroom', 'Office', 'Hallway', 'Kids Room', 'Garden'];
	let picked = $state<string[]>([]);
	let assign = $state<Record<string, string>>({});

	onMount(async () => {
		try {
			const ob = await get<{ user_created: boolean; location_set: boolean; done: boolean }>('/onboarding');
			if (ob.user_created) {
				try {
					await hub.load();
				} catch (e) {
					if (e instanceof ApiError && e.status === 401) return goto('/login?next=/onboarding');
				}
				if (ob.done) return goto('/');
				step = ob.location_set ? 2 : 1;
			}
		} catch {
			error = 'Hydrogen is unreachable';
		}
	});

	async function run(fn: () => Promise<void>) {
		busy = true;
		error = '';
		try {
			await fn();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
		}
	}

	const createAccount = (e: SubmitEvent) => {
		e.preventDefault();
		if (password !== confirm) {
			error = "Passwords don't match";
			return;
		}
		run(async () => {
			await post('/onboarding/user', { username, password, display_name: displayName });
			await hub.load();
			step = 1;
		});
	};

	function locate() {
		if (!navigator.geolocation) return;
		locating = true;
		navigator.geolocation.getCurrentPosition(
			(p) => {
				lat = Math.round(p.coords.latitude * 1000) / 1000;
				lon = Math.round(p.coords.longitude * 1000) / 1000;
				locating = false;
			},
			() => {
				locating = false;
				error = "Couldn't get your location. Enter it below.";
			},
			{ timeout: 10000 }
		);
	}

	const saveLocation = (e: SubmitEvent) => {
		e.preventDefault();
		run(async () => {
			await put('/config/location', {
				name: homeName || 'Home',
				latitude: lat ?? 0,
				longitude: lon ?? 0,
				unit_system: units,
				timezone: Intl.DateTimeFormat().resolvedOptions().timeZone
			});
			step = 2;
		});
	};

	// Rooms already created by integrations (suggested areas) start selected.
	$effect(() => {
		if (step === 3 && picked.length === 0) {
			picked = hub.areas.map((a) => a.name);
			for (const d of hub.devices) if (d.area_id) assign[d.id] = d.area_id;
		}
	});

	const finish = () =>
		run(async () => {
			for (const name of picked) {
				if (!hub.areas.some((a) => a.name.toLowerCase() === name.toLowerCase())) await post('/areas', { name });
			}
			await hub.refreshRegistry();
			for (const [device, areaName] of Object.entries(assign)) {
				const area = hub.areas.find((a) => a.id === areaName || a.name === areaName);
				const current = hub.devices.find((d) => d.id === device)?.area_id ?? null;
				if ((area?.id ?? null) !== current) await patch(`/devices/${device}`, { area_id: area?.id ?? null });
			}
			await post('/onboarding/complete');
			location.href = '/';
		});
</script>

<svelte:head><title>Set up · Hydrogen</title></svelte:head>

<main id="main" class="mx-auto flex min-h-dvh max-w-xl flex-col px-4 py-8 sm:py-14">
	<div class="flex items-center gap-3">
		<img src="/assets/hydrogen-180.png" alt="" class="rounded-xl size-10" />
		<span class="font-semibold tracking-tight">Hydrogen</span>
	</div>
	<ol class="mt-8 flex gap-2" aria-label="Setup progress">
		{#each STEPS as s, i (s)}
			<li class="flex-1" aria-current={i === step ? 'step' : undefined}>
				<div class="h-1.5 rounded-full transition-colors {i <= step ? 'bg-accent' : 'bg-surface-3'}"></div>
				<span class="mt-2 block text-xs {i === step ? 'font-semibold text-ink' : 'text-muted'}">{s}</span>
			</li>
		{/each}
	</ol>

	<section class="mt-8 rounded-[28px] bg-surface p-6 shadow-card sm:p-8">
		{#if step === 0}
			<h1 class="text-2xl font-semibold tracking-tight">Welcome to your home</h1>
			<p class="mt-1 text-muted">Everything runs on this device. No cloud account, nothing leaves your network.</p>
			<form class="mt-6 flex flex-col gap-4" onsubmit={createAccount}>
				<label class="text-sm font-medium">Your name
					<input bind:value={displayName} autocomplete="name" class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal outline-none focus:ring-2 focus:ring-accent" />
				</label>
				<label class="text-sm font-medium">Username
					<input bind:value={username} required autocomplete="username" autocapitalize="none" class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal outline-none focus:ring-2 focus:ring-accent" />
				</label>
				<div>
					<label class="text-sm font-medium">Password
						<input type="password" bind:value={password} required minlength="8" autocomplete="new-password" aria-describedby="pw-hint" class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal outline-none focus:ring-2 focus:ring-accent" />
					</label>
					<p id="pw-hint" class="mt-1 text-xs text-muted">At least 8 characters.</p>
				</div>
				<label class="text-sm font-medium">Confirm password
					<input type="password" bind:value={confirm} required autocomplete="new-password" class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal outline-none focus:ring-2 focus:ring-accent" />
				</label>
				{@render footer('Create account')}
			</form>
		{:else if step === 1}
			<h1 class="text-2xl font-semibold tracking-tight">Where is home?</h1>
			<p class="mt-1 text-muted">Used for sunrise and sunset, and the weather. It stays on this device.</p>
			<form class="mt-6 flex flex-col gap-4" onsubmit={saveLocation}>
				<label class="text-sm font-medium">Name of your home
					<input bind:value={homeName} required class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal outline-none focus:ring-2 focus:ring-accent" />
				</label>
				<button type="button" onclick={locate} class="flex h-12 items-center justify-center gap-2 rounded-2xl border border-line font-medium transition hover:bg-surface-2">
					<Icon name="map-pin" size={18} />{locating ? 'Locating…' : lat !== null ? 'Location found, update' : 'Use my current location'}
				</button>
				<div class="grid grid-cols-2 gap-3">
					<label class="text-sm font-medium">Latitude
						<input type="number" step="any" min="-90" max="90" bind:value={lat} required class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal tabular outline-none focus:ring-2 focus:ring-accent" />
					</label>
					<label class="text-sm font-medium">Longitude
						<input type="number" step="any" min="-180" max="180" bind:value={lon} required class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 font-normal tabular outline-none focus:ring-2 focus:ring-accent" />
					</label>
				</div>
				<fieldset class="flex gap-2">
					<legend class="mb-1.5 text-sm font-medium">Units</legend>
					{#each [['metric', 'Metric (°C)'], ['imperial', 'Imperial (°F)']] as const as [v, l] (v)}
						<label class="flex h-11 flex-1 cursor-pointer items-center justify-center rounded-2xl text-sm font-medium has-[:checked]:bg-ink has-[:checked]:text-bg {units === v ? '' : 'bg-surface-2 text-muted'}">
							<input type="radio" class="sr-only" bind:group={units} value={v} />{l}
						</label>
					{/each}
				</fieldset>
				{@render footer('Continue')}
			</form>
		{:else if step === 2}
			{@const devices = hub.devices}
			<h1 class="text-2xl font-semibold tracking-tight">Finding your devices</h1>
			<p class="mt-1 text-muted">Hydrogen is listening for devices that announce themselves: Zigbee2MQTT, Tasmota, ESPHome, and any running integration.</p>
			<div class="mt-6 flex items-center gap-4 rounded-3xl bg-surface-2 p-5">
				<span class="relative grid size-12 place-items-center rounded-full bg-accent-soft text-accent">
					<span class="absolute inset-0 animate-ping rounded-full bg-accent/20 motion-reduce:hidden"></span>
					<Icon name="radar" />
				</span>
				<div aria-live="polite">
					<div class="text-2xl font-semibold tabular">{devices.length}</div>
					<div class="text-sm text-muted">{devices.length === 1 ? 'device' : 'devices'} found so far</div>
				</div>
			</div>
			{#if devices.length}
				<ul class="mt-4 max-h-64 divide-y divide-line overflow-y-auto">
					{#each devices as d (d.id)}
						<li class="flex items-center gap-3 py-2.5">
							<span class="grid size-9 place-items-center rounded-xl bg-surface-2 text-muted"><Icon name="sparkles" size={16} /></span>
							<span class="min-w-0 flex-1">
								<span class="block truncate font-medium">{d.name}</span>
								<span class="block truncate text-xs text-muted">{[d.manufacturer, d.model].filter(Boolean).join(' · ') || d.integration}</span>
							</span>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="mt-4 text-sm text-muted">Nothing yet. You can add devices later; they show up on their own.</p>
			{/if}
			<button onclick={() => (step = 3)} class="mt-6 h-12 w-full rounded-full bg-accent font-semibold text-accent-ink">Continue</button>
		{:else}
			<h1 class="text-2xl font-semibold tracking-tight">Your rooms</h1>
			<p class="mt-1 text-muted">Pick the rooms you have, then put each device in one.</p>
			<div class="mt-5 flex flex-wrap gap-2" role="group" aria-label="Rooms">
				{#each [...new Set([...SUGGESTED, ...picked])] as name (name)}
					{@const on = picked.includes(name)}
					<button
						class="flex h-10 items-center gap-2 rounded-full px-4 text-sm font-medium transition {on ? 'bg-accent text-accent-ink' : 'bg-surface-2 text-ink'}"
						aria-pressed={on}
						onclick={() => (picked = on ? picked.filter((p) => p !== name) : [...picked, name])}
					>
						<Icon name={areaIcon(name)} size={16} />{name}
					</button>
				{/each}
			</div>
			{#if hub.devices.length && picked.length}
				<ul class="mt-6 flex flex-col gap-2">
					{#each hub.devices as d (d.id)}
						<li class="flex items-center gap-3">
							<label for="room-{d.id}" class="min-w-0 flex-1 truncate">{d.name}</label>
							<select id="room-{d.id}" bind:value={assign[d.id]} class="h-10 max-w-[48%] rounded-xl bg-surface-2 px-3 text-sm">
								<option value={undefined}>No room</option>
								{#each picked as name (name)}
									{@const existing = hub.areas.find((a) => a.name === name)}
									<option value={existing?.id ?? name}>{name}</option>
								{/each}
							</select>
						</li>
					{/each}
				</ul>
			{/if}
			{#if error}<p class="mt-4 text-sm font-medium text-alert" role="alert">{error}</p>{/if}
			<button disabled={busy} onclick={finish} class="mt-6 h-12 w-full rounded-full bg-accent font-semibold text-accent-ink disabled:opacity-60">
				{busy ? 'Saving…' : 'Finish'}
			</button>
		{/if}
	</section>
</main>

{#snippet footer(label: string)}
	{#if error}<p class="text-sm font-medium text-alert" role="alert">{error}</p>{/if}
	<button disabled={busy} class="mt-2 h-12 w-full rounded-full bg-accent font-semibold text-accent-ink transition active:scale-[0.98] disabled:opacity-60">
		{busy ? 'One moment…' : label}
	</button>
{/snippet}
