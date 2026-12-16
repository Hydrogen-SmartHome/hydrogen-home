<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post, put, patch, del, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { getTheme, setTheme, type Theme } from '$lib/ui.svelte';
	import { toast } from '$lib/toast.svelte';
	import { areaIcon, relativeTime } from '$lib/format';
	import { brandIcon } from '$lib/brands';
	import Marketplace from '$lib/components/Marketplace.svelte';
	import Addons from '$lib/components/Addons.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let theme = $state<Theme>(getTheme());
	let newRoom = $state('');
	let editing = $state<string | null>(null);
	let editName = $state('');
	let tokens = $state<{ id: number; name: string; created_at: number; last_used_at: number | null }[]>([]);
	let tokenName = $state('');
	let newToken = $state<string | null>(null);
	let pw = $state({ current: '', next: '' });
	let filter = $state('');
	const admin = $derived(hub.user?.is_admin ?? false);

	onMount(async () => {
		tokens = await get('/auth/tokens').catch(() => []);
	});

	async function attempt(fn: () => Promise<unknown>, ok?: string) {
		try {
			await fn();
			if (ok) toast(ok);
		} catch (e) {
			toast(e instanceof ApiError ? e.message : 'Something went wrong', 'error');
		}
	}

	const addRoom = (e: SubmitEvent) => {
		e.preventDefault();
		if (!newRoom.trim()) return;
		attempt(async () => {
			await post('/areas', { name: newRoom.trim() });
			newRoom = '';
			await hub.refreshRegistry();
		});
	};
	const renameRoom = (id: string) =>
		attempt(async () => {
			const a = hub.areas.find((x) => x.id === id)!;
			await put(`/areas/${id}`, { name: editName.trim() || a.name, floor_id: a.floor_id, icon: a.icon, sort: a.sort });
			editing = null;
			await hub.refreshRegistry();
		});
	const deleteRoom = (id: string, name: string) => {
		if (!confirm(`Delete ${name}? Its devices stay, without a room.`)) return;
		attempt(async () => {
			await del(`/areas/${id}`);
			await hub.refreshRegistry();
		}, `${name} deleted`);
	};
	const moveDevice = (id: string, area: string) =>
		attempt(async () => {
			await patch(`/devices/${id}`, { area_id: area || null });
			await hub.refreshRegistry();
		});
	const renameDevice = (id: string, name: string) =>
		attempt(async () => {
			await patch(`/devices/${id}`, { name });
			await hub.refreshRegistry();
		});

	const devices = $derived(
		hub.devices
			.filter((d) => !filter || `${d.name} ${d.manufacturer ?? ''} ${d.model ?? ''}`.toLowerCase().includes(filter.toLowerCase()))
			.sort((a, b) => a.name.localeCompare(b.name))
	);

	const createToken = (e: SubmitEvent) => {
		e.preventDefault();
		attempt(async () => {
			const r = await post<{ token: string }>('/auth/tokens', { name: tokenName || 'Token' });
			newToken = r.token;
			tokenName = '';
			tokens = await get('/auth/tokens');
		});
	};
	const changePassword = (e: SubmitEvent) => {
		e.preventDefault();
		attempt(async () => {
			await post('/auth/password', { current: pw.current, new: pw.next });
			pw = { current: '', next: '' };
			location.href = '/login';
		});
	};
	let restoring = $state(false);
	async function restore(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file || !confirm(`Restore ${file.name}? Everything changed since that backup will be replaced. Hydrogen restarts to apply it.`)) return;
		restoring = true;
		const res = await fetch('/api/backup/restore', { method: 'POST', headers: { 'content-type': 'application/octet-stream' }, body: file });
		if (!res.ok) {
			restoring = false;
			const body = await res.json().catch(() => ({}));
			toast(`Couldn’t restore: ${body.error ?? res.statusText}`, 'error');
			return;
		}
		// Wait for the restart, then reload into the restored home.
		hub.disconnect();
		await new Promise((r) => setTimeout(r, 1500));
		for (let i = 0; i < 60; i++) {
			if (await fetch('/api/health').then((r) => r.ok).catch(() => false)) break;
			await new Promise((r) => setTimeout(r, 500));
		}
		location.href = '/';
	}

	async function signOut() {
		await post('/auth/logout').catch(() => {});
		hub.disconnect();
		location.href = '/login';
	}
	const field = 'h-11 rounded-xl bg-surface-2 px-3 outline-none focus:ring-2 focus:ring-accent';
</script>

<svelte:head><title>Settings · Hydrogen</title></svelte:head>

<h1 class="mb-6 pt-2 large-title">Settings</h1>

<div class="flex flex-col gap-6">
	<section class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="s-look">
		<h2 id="s-look" class="text-[20px] leading-6 font-bold tracking-tight">Appearance</h2>
		<div class="mt-4 flex rounded-[9px] bg-surface-2 p-0.5" role="radiogroup" aria-label="Theme">
			{#each [['system', 'Automatic', 'monitor'], ['light', 'Light', 'sun'], ['dark', 'Dark', 'moon']] as const as [v, l, i] (v)}
				<button
					role="radio"
					aria-checked={theme === v}
					class="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-[7px] text-[13px] font-semibold transition {theme === v ? 'bg-segment text-ink shadow-[0_3px_8px_rgb(0_0_0/0.12),0_1px_1px_rgb(0_0_0/0.04)]' : 'text-ink'}"
					onclick={() => {
						theme = v;
						setTheme(v);
					}}><Icon name={i} size={16} />{l}</button
				>
			{/each}
		</div>
		<a href="/?kiosk" class="mt-4 inline-flex items-center gap-2 text-sm font-medium text-accent"><Icon name="maximize" size={16} />Open wall-panel (kiosk) mode</a>
	</section>

	<section id="rooms" class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="s-rooms">
		<h2 id="s-rooms" class="text-[20px] leading-6 font-bold tracking-tight">Rooms</h2>
		<ul class="mt-3 divide-y divide-line">
			{#each hub.areas as a (a.id)}
				<li class="flex items-center gap-3 py-2.5">
					<span class="grid size-9 place-items-center rounded-xl bg-surface-2 text-muted"><Icon name={areaIcon(a.name, a.icon)} size={18} /></span>
					{#if editing === a.id}
						<form class="flex flex-1 gap-2" onsubmit={(e) => (e.preventDefault(), renameRoom(a.id))}>
							<!-- svelte-ignore a11y_autofocus -->
							<input bind:value={editName} aria-label="Room name" class="{field} flex-1" autofocus />
							<button class="rounded-full bg-accent px-4 text-sm font-medium text-accent-ink">Save</button>
						</form>
					{:else}
						<span class="flex-1 font-medium">{a.name}</span>
						<span class="text-sm text-muted">{hub.entitiesIn(a.id).length} devices</span>
						{#if admin}
							<button class="grid size-9 place-items-center rounded-full text-muted hover:bg-surface-2" aria-label="Rename {a.name}" onclick={() => ((editing = a.id), (editName = a.name))}><Icon name="pencil" size={16} /></button>
							<button class="grid size-9 place-items-center rounded-full text-muted hover:bg-surface-2 hover:text-alert" aria-label="Delete {a.name}" onclick={() => deleteRoom(a.id, a.name)}><Icon name="trash" size={16} /></button>
						{/if}
					{/if}
				</li>
			{/each}
		</ul>
		{#if admin}
			<form class="mt-3 flex gap-2" onsubmit={addRoom}>
				<input bind:value={newRoom} placeholder="New room" aria-label="New room name" class="{field} flex-1" />
				<button class="flex items-center gap-1.5 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink"><Icon name="plus" size={16} />Add</button>
			</form>
		{/if}
	</section>

	<section id="devices" class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="s-devices">
		<div class="flex items-center justify-between gap-3">
			<h2 id="s-devices" class="text-[20px] leading-6 font-bold tracking-tight">Devices <span class="text-muted tabular">{hub.devices.length}</span></h2>
			<input bind:value={filter} placeholder="Filter" aria-label="Filter devices" class="{field} h-9 w-40 text-sm" />
		</div>
		<ul class="mt-3 divide-y divide-line">
			{#each devices as d (d.id)}
				{@const brand = brandIcon(d.manufacturer, d.integration, d.model, d.name)}
				<li class="flex flex-wrap items-center gap-3 py-3">
					{#if brand}<Icon name={brand} size={22} />{/if}
					<div class="min-w-0 flex-1">
						{#if admin}
							<input
								value={d.name}
								aria-label="Device name"
								class="w-full truncate rounded-lg bg-transparent font-medium outline-none focus:bg-surface-2 focus:px-2"
								onchange={(e) => renameDevice(d.id, (e.currentTarget as HTMLInputElement).value)}
							/>
						{:else}<span class="font-medium">{d.name}</span>{/if}
						<div class="truncate text-xs text-muted">
							{[d.manufacturer, d.model].filter(Boolean).join(' · ') || 'Unknown model'} · {d.integration}{hub.offline[d.integration] ? ' · offline' : ''}
						</div>
					</div>
					<select
						aria-label="Room for {d.name}"
						value={d.area_id ?? ''}
						disabled={!admin}
						onchange={(e) => moveDevice(d.id, (e.currentTarget as HTMLSelectElement).value)}
						class="h-10 rounded-xl bg-surface-2 px-3 text-sm"
					>
						<option value="">No room</option>
						{#each hub.areas as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
					</select>
				</li>
			{:else}
				<li class="py-6 text-center text-sm text-muted">No devices yet. Start an integration, or plug in a Zigbee2MQTT, Tasmota or ESPHome device.</li>
			{/each}
		</ul>
	</section>

	{#if admin}
		<Marketplace />
		<Addons />
		<section class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="s-backup">
			<h2 id="s-backup" class="text-[20px] leading-6 font-bold tracking-tight">Backup</h2>
			<p class="mt-1 text-sm text-muted">One file with your rooms, devices, automations, scenes, users and history.</p>
			<div class="mt-4 flex flex-wrap gap-2">
				<a href="/api/backup" download class="flex h-11 items-center gap-2 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink"><Icon name="arrow-down" size={16} />Download backup</a>
				<label class="flex h-11 cursor-pointer items-center gap-2 rounded-xl bg-surface-2 px-4 text-sm font-medium focus-within:ring-2 focus-within:ring-accent">
					<Icon name="arrow-up" size={16} />{restoring ? 'Restoring…' : 'Restore from file'}
					<input type="file" accept=".h2backup,application/gzip" class="sr-only" disabled={restoring} onchange={restore} />
				</label>
			</div>
		</section>
	{/if}

	<section class="rounded-[24px] bg-surface p-5 shadow-card sm:p-6" aria-labelledby="s-account">
		<h2 id="s-account" class="text-[20px] leading-6 font-bold tracking-tight">Account</h2>
		<p class="mt-1 text-sm text-muted">Signed in as {hub.user?.username}{admin ? ' (admin)' : ''}</p>
		<form class="mt-4 grid gap-2 sm:grid-cols-[1fr_1fr_auto]" onsubmit={changePassword}>
			<input type="password" bind:value={pw.current} placeholder="Current password" aria-label="Current password" autocomplete="current-password" required class={field} />
			<input type="password" bind:value={pw.next} placeholder="New password" aria-label="New password" autocomplete="new-password" minlength="8" required class={field} />
			<button class="rounded-xl bg-surface-2 px-4 text-sm font-medium">Change password</button>
		</form>

		<h3 class="mt-6 font-semibold">API tokens</h3>
		<p class="text-sm text-muted">For scripts and other apps: send <code class="rounded bg-surface-2 px-1">Authorization: Bearer &lt;token&gt;</code>.</p>
		{#if newToken}
			<div class="mt-3 rounded-2xl bg-ok-soft p-3 text-sm" role="status">
				<div class="font-medium text-ok">Copy this token now. It won't be shown again.</div>
				<code class="mt-1 block break-all select-all">{newToken}</code>
			</div>
		{/if}
		<ul class="mt-3 divide-y divide-line">
			{#each tokens as t (t.id)}
				<li class="flex items-center gap-3 py-2.5 text-sm">
					<Icon name="key" size={16} class="text-muted" />
					<span class="flex-1 font-medium">{t.name}</span>
					<span class="text-muted">{t.last_used_at ? `used ${relativeTime(t.last_used_at)}` : 'never used'}</span>
					<button
						class="grid size-8 place-items-center rounded-full text-muted hover:text-alert"
						aria-label="Revoke {t.name}"
						onclick={() => attempt(async () => { await del(`/auth/tokens/${t.id}`); tokens = tokens.filter((x) => x.id !== t.id); })}
					><Icon name="trash" size={15} /></button>
				</li>
			{/each}
		</ul>
		<form class="mt-2 flex gap-2" onsubmit={createToken}>
			<input bind:value={tokenName} placeholder="Token name, e.g. Wall tablet" aria-label="Token name" class="{field} flex-1" />
			<button class="rounded-xl bg-surface-2 px-4 text-sm font-medium">Create</button>
		</form>

		<button class="mt-6 flex items-center gap-2 text-sm font-medium text-alert" onclick={signOut}><Icon name="log-out" size={16} />Sign out</button>
	</section>

	<p class="text-center text-xs text-muted">Hydrogen {hub.config?.version}</p>
</div>
