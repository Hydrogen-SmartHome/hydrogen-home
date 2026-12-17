<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { get, post, put, del, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import { location } from '$lib/location.svelte';
	import { relativeTime } from '$lib/format';
	import Icon from '$lib/components/Icon.svelte';
	import Sheet from '$lib/components/Sheet.svelte';
	import type { User } from '$lib/types';

	interface Person {
		id: string;
		name: string;
		user_id: number | null;
		trackers: string[];
		share_location: boolean;
		is_me: boolean;
		entity_id: string | null;
		state: string | null;
		since: number | null;
		source: string | null;
		last_seen: number | null;
	}
	interface Zone {
		id: string;
		name: string;
		latitude: number;
		longitude: number;
		radius_m: number;
	}
	interface Settings {
		home_radius_m: number;
		stale_after_min: number;
		stale_is_away: boolean;
	}
	interface Data {
		people: Person[];
		zones: Zone[];
		settings: Settings;
		anyone_home: boolean | null;
	}

	let data = $state<Data | null>(null);
	let users = $state<User[]>([]);
	const admin = $derived(hub.user?.is_admin ?? false);
	const me = $derived(data?.people.find((p) => p.is_me));

	async function load() {
		data = await get<Data>('/presence');
	}
	onMount(() => {
		load();
		if (admin) get<User[]>('/users').then((u) => (users = u));
		const t = setInterval(load, 20_000);
		return () => clearInterval(t);
	});

	// Live state from the websocket, so the page follows changes without polling.
	const live = (p: Person) => (p.entity_id ? (hub.states[p.entity_id]?.v as string | undefined) : undefined) ?? p.state ?? 'unknown';
	const placeLabel = (s: string) => (s === 'home' ? 'Home' : s === 'away' ? 'Away' : s === 'unknown' ? 'Unknown' : s);
	const placeClass = (s: string) => (s === 'home' ? 'bg-ok-soft text-ok' : s === 'unknown' ? 'bg-surface-2 text-muted' : s === 'away' ? 'bg-surface-2 text-ink' : 'bg-cool-soft text-cool');

	// Trackers: presence sensors, things with a position, and sensors that say home/away.
	const trackerOptions = $derived(
		Object.values(hub.entities)
			.filter((e) => e.integration !== 'presence')
			.filter((e) => {
				const s = hub.states[e.id];
				if (e.kind === 'binary_sensor' && ['presence', 'occupancy'].includes(e.device_class ?? '')) return true;
				if (s?.a && 'latitude' in s.a && 'longitude' in s.a) return true;
				return e.kind === 'sensor' && ['home', 'not_home', 'away'].includes(String(s?.v ?? ''));
			})
			.sort((a, b) => a.name.localeCompare(b.name))
	);

	// ---- person editor
	let editing = $state<{ id: string | null; name: string; user_id: number | null; trackers: string[] } | null>(null);
	let personOpen = $state(false);
	function editPerson(p?: Person) {
		editing = p ? { id: p.id, name: p.name, user_id: p.user_id, trackers: [...p.trackers] } : { id: null, name: '', user_id: null, trackers: [] };
		personOpen = true;
	}
	async function savePerson(e: SubmitEvent) {
		e.preventDefault();
		if (!editing) return;
		const body = { name: editing.name, user_id: editing.user_id, trackers: editing.trackers };
		try {
			if (editing.id) await put(`/presence/people/${editing.id}`, body);
			else await post('/presence/people', body);
			personOpen = false;
			await Promise.all([load(), hub.load()]);
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t save', 'error');
		}
	}
	async function removePerson() {
		if (!editing?.id || !confirm(`Remove ${editing.name}?`)) return;
		await del(`/presence/people/${editing.id}`);
		personOpen = false;
		await Promise.all([load(), hub.load()]);
	}

	// ---- zones
	let zone = $state<{ id: string | null; name: string; latitude: number | null; longitude: number | null; radius_m: number } | null>(null);
	let zoneOpen = $state(false);
	function editZone(z?: Zone) {
		zone = z ? { ...z } : { id: null, name: '', latitude: null, longitude: null, radius_m: 150 };
		zoneOpen = true;
	}
	function here() {
		navigator.geolocation?.getCurrentPosition(
			(p) => {
				if (!zone) return;
				zone.latitude = Math.round(p.coords.latitude * 1e5) / 1e5;
				zone.longitude = Math.round(p.coords.longitude * 1e5) / 1e5;
			},
			() => toast('Couldn’t get your location', 'error')
		);
	}
	async function saveZone(e: SubmitEvent) {
		e.preventDefault();
		if (!zone) return;
		const body = { name: zone.name, latitude: Number(zone.latitude), longitude: Number(zone.longitude), radius_m: Number(zone.radius_m) };
		try {
			if (zone.id) await put(`/presence/zones/${zone.id}`, body);
			else await post('/presence/zones', body);
			zoneOpen = false;
			load();
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t save', 'error');
		}
	}
	async function removeZone() {
		if (!zone?.id) return;
		await del(`/presence/zones/${zone.id}`);
		zoneOpen = false;
		load();
	}

	// ---- settings and sharing
	async function saveSettings() {
		if (!data) return;
		try {
			await put('/presence/settings', $state.snapshot(data.settings));
			toast('Saved');
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t save', 'error');
		}
	}
	async function setConsent(share: boolean) {
		try {
			await put('/presence/sharing', { share });
			location.setDevice(share);
			await load();
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t change sharing', 'error');
		}
	}
	async function awayRoutine() {
		try {
			const r = await post<{ id: string }>('/presence/away-routine');
			goto(`/automations/${r.id}`);
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t create it', 'error');
		}
	}
	const field = 'mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3';
</script>

<svelte:head><title>People · Hydrogen</title></svelte:head>

<div class="mb-5 flex items-center gap-3 pt-2">
	<h1 class="mr-auto large-title">People</h1>
	{#if admin}
		<button class="flex h-10 items-center gap-1.5 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink" onclick={() => editPerson()}><Icon name="plus" size={16} />Person</button>
	{/if}
</div>

{#if data}
	{#if data.people.length}
		{@const home = data.people.filter((p) => live(p) === 'home')}
		<p class="mb-4 text-muted" aria-live="polite">
			{home.length === 0 ? 'Nobody is home.' : home.length === data.people.length ? 'Everyone is home.' : `${home.map((p) => p.name).join(', ')} ${home.length === 1 ? 'is' : 'are'} home.`}
		</p>
		<ul class="grid gap-3 sm:grid-cols-2">
			{#each data.people as p (p.id)}
				{@const s = live(p)}
				<li class="flex items-center gap-4 rounded-[22px] bg-surface p-4 shadow-card">
					<span class="grid size-12 shrink-0 place-items-center rounded-full bg-surface-2 text-lg font-semibold">{p.name.slice(0, 1).toUpperCase()}</span>
					<div class="min-w-0 flex-1">
						<div class="font-semibold">{p.name}{p.is_me ? ' (you)' : ''}</div>
						<div class="mt-0.5 text-xs text-muted">
							{#if p.last_seen}Seen {relativeTime(p.last_seen)}{p.source === 'shared' ? ' via their phone' : ''}{:else if !p.trackers.length && !p.share_location}No trackers yet{:else}No recent reports{/if}
						</div>
					</div>
					<span class="rounded-full px-3 py-1 text-sm font-medium {placeClass(s)}">{placeLabel(s)}</span>
					{#if admin}<button class="grid size-9 place-items-center rounded-full text-muted hover:bg-surface-2" aria-label="Edit {p.name}" onclick={() => editPerson(p)}><Icon name="pencil" size={16} /></button>{/if}
				</li>
			{/each}
		</ul>
	{:else}
		<div class="rounded-[28px] bg-surface p-8 text-center shadow-card">
			<Icon name="users" size={32} class="mx-auto text-muted" />
			<h2 class="mt-3 text-lg font-semibold">Who lives here?</h2>
			<p class="mx-auto mt-1 max-w-md text-sm text-muted">Add the people in your home and link their phones or presence sensors. Hydrogen then knows when the last person leaves.</p>
		</div>
	{/if}

	{#if me}
		<section class="mt-6 rounded-[22px] bg-surface p-5 shadow-card" aria-labelledby="share-h">
			<div class="flex items-start gap-4">
				<span class="grid size-10 shrink-0 place-items-center rounded-2xl bg-accent-soft text-accent"><Icon name="map-pin" size={19} /></span>
				<div class="min-w-0 flex-1">
					<h2 id="share-h" class="font-semibold">Share my location</h2>
					<p class="mt-0.5 text-sm text-muted">
						This browser sends your position to Hydrogen while the app is open, so your home can tell when you arrive or leave. Only your last position is kept. Everyone in the household can see where you are.
					</p>
					{#if me.share_location && location.device}
						<p class="mt-2 text-xs text-muted">
							{location.error || (location.lastSent ? `Sent ${relativeTime(location.lastSent)} · ${placeLabel(location.place ?? 'unknown')}` : 'Waiting for a position…')}
						</p>
					{/if}
				</div>
				<button
					role="switch"
					aria-checked={me.share_location && location.device}
					aria-label="Share my location"
					disabled={!location.supported}
					class="relative h-[31px] w-[51px] shrink-0 rounded-full transition-colors {me.share_location && location.device ? 'bg-switch' : 'bg-surface-3'}"
					onclick={() => setConsent(!(me.share_location && location.device))}
				>
					<span class="absolute top-[2px] size-[27px] rounded-full bg-white shadow transition-[left] {me.share_location && location.device ? 'left-[22px]' : 'left-[2px]'}"></span>
				</button>
			</div>
		</section>
	{/if}

	<section class="mt-8" aria-labelledby="zones-h">
		<div class="mb-3 flex items-center justify-between">
			<h2 id="zones-h" class="section-title">Zones</h2>
			{#if admin}<button class="text-sm font-medium text-accent" onclick={() => editZone()}>New zone</button>{/if}
		</div>
		<ul class="flex flex-col divide-y divide-line rounded-[22px] bg-surface px-4 shadow-card">
			<li class="flex items-center gap-3 py-3">
				<Icon name="home" size={18} class="text-muted" />
				<span class="flex-1 font-medium">Home</span>
				<span class="text-sm text-muted tabular">{data.settings.home_radius_m} m around your home location</span>
			</li>
			{#each data.zones as z (z.id)}
				<li class="flex items-center gap-3 py-3">
					<Icon name="map-pin" size={18} class="text-muted" />
					<span class="flex-1 font-medium">{z.name}</span>
					<span class="text-sm text-muted tabular">{z.radius_m} m</span>
					{#if admin}<button class="grid size-8 place-items-center rounded-full text-muted hover:bg-surface-2" aria-label="Edit {z.name}" onclick={() => editZone(z)}><Icon name="pencil" size={15} /></button>{/if}
				</li>
			{/each}
		</ul>
	</section>

	{#if admin}
		<section class="mt-8 rounded-[22px] bg-surface p-5 shadow-card" aria-labelledby="rules-h">
			<h2 id="rules-h" class="font-semibold">Rules</h2>
			<div class="mt-3 grid gap-3 sm:grid-cols-2">
				<label class="text-sm font-medium">Home radius (m)<input type="number" min="10" max="5000" bind:value={data.settings.home_radius_m} class={field} /></label>
				<label class="text-sm font-medium">Ignore reports older than (min)<input type="number" min="5" max="10080" bind:value={data.settings.stale_after_min} class={field} /></label>
			</div>
			<label class="mt-3 flex items-center gap-2 text-sm">
				<input type="checkbox" bind:checked={data.settings.stale_is_away} class="size-4 accent-[var(--color-accent)]" />
				Count someone with only old reports as away
			</label>
			<div class="mt-4 flex flex-wrap gap-2">
				<button class="h-10 rounded-full bg-surface-2 px-4 text-sm font-medium" onclick={saveSettings}>Save rules</button>
				<button class="flex h-10 items-center gap-1.5 rounded-full bg-surface-2 px-4 text-sm font-medium" disabled={!data.people.length} onclick={awayRoutine}><Icon name="bot" size={16} />Create away routine</button>
			</div>
			<p class="mt-2 text-xs text-muted">The away routine turns the lights off two minutes after the last person leaves. You can change what it does in the editor.</p>
		</section>
	{/if}
{/if}

{#if editing}
	<Sheet bind:open={personOpen} title={editing.id ? 'Edit person' : 'New person'}>
		<form class="flex flex-col gap-4 px-5" onsubmit={savePerson}>
			<label class="text-sm font-medium">Name<input bind:value={editing.name} required maxlength="64" class={field} /></label>
			<label class="text-sm font-medium"
				>Hydrogen account
				<select bind:value={editing.user_id} class={field}>
					<option value={null}>None</option>
					{#each users as u (u.id)}<option value={u.id}>{u.display_name} ({u.username})</option>{/each}
				</select>
			</label>
			<p class="-mt-2 text-xs text-muted">Linking an account lets that person share their phone’s location themselves.</p>
			<fieldset>
				<legend class="text-sm font-medium">Trackers</legend>
				{#if trackerOptions.length}
					<div class="mt-2 flex flex-wrap gap-2">
						{#each trackerOptions as t (t.id)}
							{@const on = editing.trackers.includes(t.id)}
							<button
								type="button"
								aria-pressed={on}
								class="h-9 rounded-full px-3 text-sm {on ? 'bg-ink text-bg' : 'bg-surface-2 text-muted'}"
								onclick={() => editing && (editing.trackers = on ? editing.trackers.filter((x) => x !== t.id) : [...editing.trackers, t.id])}>{t.name}</button
							>
						{/each}
					</div>
				{:else}
					<p class="mt-1 text-sm text-muted">No trackers found. Presence sensors, router integrations and anything that reports a position show up here.</p>
				{/if}
			</fieldset>
			<div class="flex gap-2">
				{#if editing.id}<button type="button" class="h-12 rounded-2xl bg-alert-soft px-5 font-medium text-alert" onclick={removePerson}>Remove</button>{/if}
				<button class="h-12 flex-1 rounded-2xl bg-accent font-semibold text-accent-ink">Save</button>
			</div>
		</form>
	</Sheet>
{/if}

{#if zone}
	<Sheet bind:open={zoneOpen} title={zone.id ? 'Edit zone' : 'New zone'}>
		<form class="flex flex-col gap-4 px-5" onsubmit={saveZone}>
			<label class="text-sm font-medium">Name<input bind:value={zone.name} required maxlength="64" placeholder="Work" class={field} /></label>
			<div class="grid grid-cols-2 gap-3">
				<label class="text-sm font-medium">Latitude<input type="number" step="any" bind:value={zone.latitude} required class={field} /></label>
				<label class="text-sm font-medium">Longitude<input type="number" step="any" bind:value={zone.longitude} required class={field} /></label>
			</div>
			<button type="button" class="flex items-center gap-1.5 self-start text-sm font-medium text-accent" onclick={here}><Icon name="map-pin" size={15} />Use my current location</button>
			<label class="text-sm font-medium">Radius (m)<input type="number" min="10" max="50000" bind:value={zone.radius_m} required class={field} /></label>
			<div class="flex gap-2">
				{#if zone.id}<button type="button" class="h-12 rounded-2xl bg-alert-soft px-5 font-medium text-alert" onclick={removeZone}>Delete</button>{/if}
				<button class="h-12 flex-1 rounded-2xl bg-accent font-semibold text-accent-ink">Save</button>
			</div>
		</form>
	</Sheet>
{/if}
