<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import type { IconName } from '$lib/icons';
	import { get, post, put, patch, del, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { getTheme, setTheme, type Theme } from '$lib/ui.svelte';
	import { toast } from '$lib/toast.svelte';
	import { areaIcon, relativeTime } from '$lib/format';
	import { brandIcon } from '$lib/brands';
	import HouseEditor from '$lib/components/HouseEditor.svelte';
	import Marketplace from '$lib/components/Marketplace.svelte';
	import Addons from '$lib/components/Addons.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { people } from '$lib/people.svelte';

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

	// iOS-style: a short list of categories, each with its own page. The URL hash picks one,
	// so /settings#rooms and /settings#devices keep working as deep links.
	type Section = { id: string; label: string; icon: IconName; tint: string; value?: string; admin?: boolean };
	const groups = $derived(
		(<Section[][]>[
			[{ id: 'general', label: 'General', icon: 'settings', tint: '#8e8e93', value: theme === 'system' ? 'Automatic' : theme === 'light' ? 'Light' : 'Dark' }],
			[
				{ id: 'rooms', label: 'Rooms', icon: 'home', tint: '#ff9500', value: String(hub.areas.length) },
				{ id: 'devices', label: 'Devices', icon: 'plug', tint: '#007aff', value: String(hub.devices.length) }
			],
			[
				{ id: 'addons', label: 'Add-ons', icon: 'sparkles', tint: '#af52de', admin: true },
				{ id: 'backup', label: 'Backup', icon: 'shield', tint: '#34c759', admin: true }
			],
			[
				{ id: 'account', label: 'Account', icon: 'key', tint: '#5856d6', value: hub.user?.username },
				{ id: 'tokens', label: 'API tokens', icon: 'zap', tint: '#ff2d55', value: String(tokens.length) }
			]
		])
			.map((g) => g.filter((x) => !x.admin || admin))
			.filter((g) => g.length)
	);
	const sections = $derived(groups.flat());
	const picked = $derived(sections.find((x) => `#${x.id}` === page.url.hash) ?? null);
	/** Wide screens always show a page; phones show the list until one is picked. */
	const shown = $derived(picked ?? sections[0]);
</script>

<svelte:head><title>Settings · Hydrogen</title></svelte:head>

{#snippet card(title: string, body: import('svelte').Snippet, note = '')}
	<section class="rounded-[20px] bg-surface p-4 shadow-card sm:p-5">
		{#if title}<h3 class="mb-3 text-[15px] font-semibold">{title}</h3>{/if}
		{@render body()}
		{#if note}<p class="mt-3 text-[13px] text-muted">{note}</p>{/if}
	</section>
{/snippet}

<div class="grid gap-6 md:grid-cols-[17rem_1fr] md:items-start lg:gap-10">
	<nav aria-label="Settings sections" class="md:sticky md:top-20 {picked ? 'hidden md:block' : ''}">
		<h1 class="mb-5 pt-2 large-title">Settings</h1>
		<div class="flex flex-col gap-5">
			{#each groups as g, gi (gi)}
				<ul class="overflow-hidden rounded-[14px] bg-surface shadow-card">
					{#each g as x (x.id)}
						{@const on = shown?.id === x.id}
						<li class="border-line [&:not(:last-child)>a>span:last-child]:border-b">
							<a
								href="#{x.id}"
								aria-current={picked?.id === x.id ? 'page' : undefined}
								class="flex items-center gap-3 pl-3.5 transition {on ? 'md:bg-accent md:text-accent-ink' : 'hover:bg-surface-2'}"
							>
								<span class="grid size-[30px] shrink-0 place-items-center rounded-[8px] text-white" style="background: {x.tint}">
									<Icon name={x.icon} size={17} stroke={2.2} />
								</span>
								<span class="flex min-h-12 flex-1 items-center gap-2 border-line pr-3">
									<span class="flex-1 text-[17px]">{x.label}</span>
									{#if x.value}<span class="text-[15px] tabular {on ? 'md:text-accent-ink/80' : 'text-muted'}">{x.value}</span>{/if}
									<Icon name="chevron-right" size={16} stroke={2.4} class={on ? 'md:text-accent-ink/70' : 'text-faint'} />
								</span>
							</a>
						</li>
					{/each}
				</ul>
			{/each}
			<p class="text-center text-xs text-muted">Hydrogen {hub.config?.version}</p>
		</div>
	</nav>

	{#if shown}
		<div class="min-w-0 {picked ? '' : 'hidden md:block'}">
			<a href="/settings" class="-ml-1.5 inline-flex h-9 items-center gap-0.5 pr-2 text-[17px] text-accent md:hidden"><Icon name="chevron-left" size={24} stroke={2.4} />Settings</a>
			<h2 class="mb-5 pt-1 large-title md:pt-2">{shown.label}</h2>
			<div class="flex flex-col gap-5">
				{#if shown.id === 'general'}
					{#snippet appearance()}
						<div class="flex rounded-[9px] bg-surface-2 p-0.5" role="radiogroup" aria-label="Theme">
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
					{/snippet}
					{@render card('Appearance', appearance, 'Automatic follows your device’s light or dark setting.')}
					{#if admin}
						{#snippet house()}<HouseEditor />{/snippet}
						{@render card('Dashboard house', house, 'Updates the Home and Energy artwork for everyone. Your original 3D file stays unchanged.')}
					{/if}
					{#snippet kiosk()}
						<a href="/?kiosk" class="flex items-center gap-2 text-[15px] font-medium text-accent"><Icon name="maximize" size={16} />Open wall-panel mode</a>
					{/snippet}
					{@render card('Wall panel', kiosk, 'A big clock and your rooms, with the screen kept awake. Good for a tablet on the wall.')}
					{#snippet picker()}
						<label class="flex items-center gap-3">
							<span class="flex-1 text-[15px]">Ask who’s here when the dashboard opens</span>
							<input type="checkbox" role="switch" class="sr-only" checked={people.enabled} onchange={(e) => people.setEnabled((e.currentTarget as HTMLInputElement).checked)} />
							<span aria-hidden="true" class="relative h-[31px] w-[51px] shrink-0 rounded-full transition-colors duration-200 {people.enabled ? 'bg-switch' : 'bg-surface-3'}">
								<span class="absolute top-[2px] size-[27px] rounded-full bg-white shadow-[0_3px_8px_rgb(0_0_0/0.15),0_3px_1px_rgb(0_0_0/0.06)] transition-[left] duration-200 {people.enabled ? 'left-[22px]' : 'left-[2px]'}"></span>
							</span>
						</label>
						<label class="mt-3 flex items-center gap-3 border-t border-line pt-3 {people.enabled ? '' : 'opacity-50'}">
							<span class="flex-1 text-[15px]">Back to the picker after</span>
							<input
								type="number"
								min="1"
								max="240"
								value={people.minutes}
								disabled={!people.enabled}
								aria-label="Minutes before returning to the picker"
								class="{field} h-9 w-20 text-right tabular"
								onchange={(e) => people.setMinutes(Number((e.currentTarget as HTMLInputElement).value))}
							/>
							<span class="text-[15px] text-muted">min</span>
						</label>
					{/snippet}
					{@render card('Who’s here', picker, people.list.length ? 'Counts minutes without anyone touching the screen. Applies to this device only.' : 'Add the people who live here on the People page first.')}
				{:else if shown.id === 'rooms'}
					{#snippet rooms()}
						<ul class="divide-y divide-line">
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
							{:else}
								<li class="py-4 text-center text-sm text-muted">No rooms yet.</li>
							{/each}
						</ul>
						{#if admin}
							<form class="mt-3 flex gap-2" onsubmit={addRoom}>
								<input bind:value={newRoom} placeholder="New room" aria-label="New room name" class="{field} flex-1" />
								<button class="flex items-center gap-1.5 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink"><Icon name="plus" size={16} />Add</button>
							</form>
						{/if}
					{/snippet}
					{@render card('', rooms, 'Deleting a room keeps its devices; they move to “without a room”.')}
				{:else if shown.id === 'devices'}
					{#if admin}
						<a class="inline-block font-medium text-accent" href="/devices/add">Add devices</a>
					{/if}
					<input bind:value={filter} placeholder="Search devices" aria-label="Filter devices" class="{field} w-full bg-surface shadow-card" />
					{#snippet deviceList()}
						<ul class="divide-y divide-line">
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
								<li class="py-6 text-center text-sm text-muted">{filter ? `Nothing matches “${filter}”.` : 'No devices yet. Enable an add-on, or plug in a Zigbee2MQTT, Tasmota or ESPHome device.'}</li>
							{/each}
						</ul>
					{/snippet}
					{@render card('', deviceList, admin ? 'Tap a name to rename it.' : '')}
				{:else if shown.id === 'addons'}
					<Addons />
					<Marketplace />
				{:else if shown.id === 'backup'}
					{#snippet backup()}
						<div class="flex flex-wrap gap-2">
							<a href="/api/backup" download class="flex h-11 items-center gap-2 rounded-full bg-accent px-4 text-sm font-medium text-accent-ink"><Icon name="arrow-down" size={16} />Download backup</a>
							<label class="flex h-11 cursor-pointer items-center gap-2 rounded-full bg-surface-2 px-4 text-sm font-medium focus-within:ring-2 focus-within:ring-accent">
								<Icon name="arrow-up" size={16} />{restoring ? 'Restoring…' : 'Restore from file'}
								<input type="file" accept=".h2backup,application/gzip" class="sr-only" disabled={restoring} onchange={restore} />
							</label>
						</div>
					{/snippet}
					{@render card('', backup, 'One file with your rooms, devices, automations, scenes, users and history. Restoring replaces everything and restarts Hydrogen.')}
				{:else if shown.id === 'account'}
					{#snippet who()}
						<div class="flex items-center gap-3">
							<span class="grid size-12 place-items-center rounded-full bg-accent text-lg font-semibold text-accent-ink">{(hub.user?.display_name ?? '?').slice(0, 1).toUpperCase()}</span>
							<div>
								<div class="font-semibold">{hub.user?.display_name}</div>
								<div class="text-sm text-muted">{hub.user?.username}{admin ? ' · administrator' : ''}</div>
							</div>
						</div>
					{/snippet}
					{@render card('', who)}
					{#snippet password()}
						<form class="grid gap-2" onsubmit={changePassword}>
							<input type="password" bind:value={pw.current} placeholder="Current password" aria-label="Current password" autocomplete="current-password" required class={field} />
							<input type="password" bind:value={pw.next} placeholder="New password" aria-label="New password" autocomplete="new-password" minlength="8" required class={field} />
							<button class="h-11 rounded-full bg-surface-2 px-4 text-sm font-medium">Change password</button>
						</form>
					{/snippet}
					{@render card('Password', password, 'At least 8 characters. You’ll be signed out everywhere.')}
					<button class="h-12 rounded-[14px] bg-surface text-[17px] text-alert shadow-card" onclick={signOut}>Sign out</button>
				{:else if shown.id === 'tokens'}
					{#if newToken}
						<div class="rounded-[20px] bg-ok-soft p-4 text-sm" role="status">
							<div class="font-medium text-ok">Copy this token now. It won't be shown again.</div>
							<code class="mt-1 block break-all select-all">{newToken}</code>
						</div>
					{/if}
					{#snippet tokenList()}
						{#if tokens.length}
							<ul class="mb-3 divide-y divide-line">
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
						{/if}
						<form class="flex gap-2" onsubmit={createToken}>
							<input bind:value={tokenName} placeholder="Token name, e.g. Wall tablet" aria-label="Token name" class="{field} flex-1" />
							<button class="rounded-full bg-accent px-4 text-sm font-medium text-accent-ink">Create</button>
						</form>
					{/snippet}
					{@render card('', tokenList, 'For scripts and other apps. Send the header Authorization: Bearer <token>.')}
				{/if}
			</div>
		</div>
	{/if}
</div>
