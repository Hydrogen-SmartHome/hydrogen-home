<script lang="ts">
	import '../app.css';
	import { onMount, type Snippet } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { ui } from '$lib/ui.svelte';
	import { stateLabel } from '$lib/format';
	import Sheet from '$lib/components/Sheet.svelte';
	import EntityControl from '$lib/components/EntityControl.svelte';
	import CommandPalette from '$lib/components/CommandPalette.svelte';
	import Toasts from '$lib/components/Toasts.svelte';
	import PersonPicker from '$lib/components/PersonPicker.svelte';
	import { people as household } from '$lib/people.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { location } from '$lib/location.svelte';

	let { children }: { children: Snippet } = $props();
	const bare = $derived(page.url.pathname.startsWith('/login') || page.url.pathname.startsWith('/onboarding'));
	let booting = $state(true);

	let controlOpen = $state(false);
	$effect(() => {
		controlOpen = ui.control !== null;
	});
	$effect(() => {
		if (!controlOpen) ui.control = null;
	});
	const controlled = $derived(ui.control ? (hub.entities[ui.control.id] ?? ui.control) : null);
	const people = $derived(Object.values(hub.entities).filter((e) => e.integration === 'presence' && e.capabilities?.person));
	const peopleHome = $derived(people.filter((e) => hub.states[e.id]?.v === 'home').length);

	async function boot() {
		const path = page.url.pathname;
		if (path.startsWith('/onboarding') || path.startsWith('/login')) {
			booting = false;
			return;
		}
		try {
			const ob = await get<{ user_created: boolean; done: boolean }>('/onboarding');
			if (!ob.user_created) return goto('/onboarding', { replaceState: true });
			await hub.load();
			await household.load();
			if (!hub.config?.onboarded && hub.user?.is_admin) return goto('/onboarding', { replaceState: true });
			location.start();
		} catch (e) {
			if (e instanceof ApiError && e.status === 401) {
				return goto(`/login?next=${encodeURIComponent(path + page.url.search)}`, { replaceState: true });
			}
		} finally {
			booting = false;
		}
	}

	let wakeLock: { release(): Promise<void> } | null = null;
	async function keepAwake() {
		if (!ui.kiosk) return;
		try {
			wakeLock = await (navigator as any).wakeLock?.request('screen');
		} catch {
			/* not supported or denied */
		}
	}

	onMount(() => {
		// ?kiosk=0 (or the exit button) leaves wall-panel mode; it otherwise sticks for the tab.
		if (page.url.searchParams.get('kiosk') === '0') sessionStorage.removeItem('h2.kiosk');
		const kiosk = (page.url.searchParams.has('kiosk') && page.url.searchParams.get('kiosk') !== '0') || sessionStorage.getItem('h2.kiosk') === '1';
		if (kiosk) {
			ui.kiosk = true;
			sessionStorage.setItem('h2.kiosk', '1');
			keepAwake();
			document.addEventListener('visibilitychange', () => document.visibilityState === 'visible' && keepAwake());
		}
		if ('serviceWorker' in navigator && !import.meta.env.DEV) {
			navigator.serviceWorker.register('/service-worker.js', { type: 'module' }).catch(() => {});
		}
		boot();
		return () => {
			wakeLock?.release();
		};
	});

	function exitKiosk(settings = false) {
		sessionStorage.removeItem('h2.kiosk');
		ui.kiosk = false;
		wakeLock?.release();
		wakeLock = null;
		if (settings) goto('/settings', { replaceState: true });
		else if (page.url.searchParams.has('kiosk')) goto('/', { replaceState: true });
	}

	function onkeydown(e: KeyboardEvent) {
		if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			if (hub.ready) ui.palette = !ui.palette;
		} else if (e.key === '/' && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) && hub.ready && !ui.palette) {
			e.preventDefault();
			ui.palette = true;
		}
	}
</script>

<svelte:window {onkeydown} />

<a href="#main" class="sr-only-focusable fixed top-2 left-2 z-50 rounded-xl bg-ink px-4 py-2 text-bg">Skip to content</a>

{#if bare}
	{@render children()}
{:else if booting || !hub.ready}
	<div class="grid min-h-dvh place-items-center" aria-busy="true" aria-label="Loading">
		<div class="size-10 animate-pulse rounded-2xl bg-surface-3"></div>
	</div>
{:else}
	{#if ui.kiosk}
		<div class="chrome fixed top-[max(0.75rem,env(safe-area-inset-top))] right-3 z-30 flex items-center gap-1 rounded-full">
			<button class="flex h-9 items-center gap-1.5 rounded-full px-3 text-[13px] font-medium text-muted hover:text-ink" onclick={() => exitKiosk()}>
				<Icon name="x" size={15} stroke={2.4} />Exit wall panel
			</button>
			<button class="grid size-9 place-items-center rounded-full bg-surface-2 hover:bg-surface-3" aria-label="Settings" title="Settings" onclick={() => exitKiosk(true)}>
				<Icon name="settings" size={19} />
			</button>
		</div>
	{/if}
	{#if !ui.kiosk}
		<header class="bar sticky top-0 z-30 border-b border-line/60">
			<div class="mx-auto flex h-13 max-w-6xl items-center gap-2 px-4 sm:h-14 sm:px-6">
				<span class="mr-auto flex min-w-0 items-center gap-2 text-[17px] font-semibold">
					<img src="/assets/hydrogen-180.png" alt="" class="size-7 rounded-[7px]" />
					<span class="truncate">{hub.config?.location?.name ?? 'Hydrogen'}</span>
				</span>
				<!-- One nav: a segmented control in the bar on wide screens, a tab bar on phones. -->
				<nav
					aria-label="Main"
					class="chrome fixed inset-x-0 bottom-0 z-30 flex border-t border-line/60 pb-[env(safe-area-inset-bottom)] sm:static sm:z-auto sm:mr-2 sm:gap-0.5 sm:rounded-full sm:border-0 sm:bg-surface-2/80 sm:p-0.5 sm:pb-0.5 sm:backdrop-filter-none"
				>
					{#each [{ href: '/', label: 'Home', icon: 'home' }, { href: '/dashboards', label: 'Dashboards', icon: 'layout' }, { href: '/automations', label: 'Automations', icon: 'bot' }, { href: '/energy', label: 'Energy', icon: 'zap' }] as const as t (t.href)}
						{@const current = t.href === '/' ? page.url.pathname === '/' || page.url.pathname.startsWith('/room') : page.url.pathname.startsWith(t.href)}
						<a
							href={t.href}
							aria-current={current ? 'page' : undefined}
							class="flex h-[49px] flex-1 flex-col items-center justify-center gap-0.5 text-[10px] font-medium transition sm:h-8 sm:flex-none sm:flex-row sm:gap-1.5 sm:rounded-full sm:px-3.5 sm:text-[13px] {current
								? 'text-accent sm:bg-segment sm:text-ink sm:shadow-[0_1px_3px_rgb(0_0_0/0.12)]'
								: 'text-muted hover:text-ink'}"
						>
							<Icon name={t.icon} size={22} stroke={current ? 2.2 : 1.8} class="sm:hidden" />
							{t.label}
						</a>
					{/each}
				</nav>
				{#if household.enabled && household.current}
					<button
						class="flex h-9 shrink-0 items-center gap-2 rounded-full bg-accent/10 px-1 text-[13px] font-semibold text-accent transition hover:bg-accent/20 lg:pr-3"
						aria-label="Switch person"
						title="Switch person"
						onclick={() => household.reset()}
					>
						<span class="grid size-7 place-items-center rounded-full bg-accent text-white">{Array.from(household.current.name.trim())[0]?.toUpperCase()}</span>
						<span class="hidden lg:inline">Switch person</span>
					</button>
				{/if}
				<a
					href="/people"
					class="flex h-9 items-center gap-1.5 rounded-full bg-surface-2/80 px-3 text-[13px] font-medium transition hover:bg-surface-3 {page.url.pathname.startsWith('/people') ? 'text-ink' : 'text-muted'}"
					aria-label={people.length ? `People: ${peopleHome} of ${people.length} home` : 'People'}
				>
					<Icon name="users" size={17} />
					{#if people.length}<span class="tabular">{peopleHome}/{people.length}</span>{/if}
				</a>
				<button
					class="grid size-9 shrink-0 place-items-center rounded-full bg-surface-2/80 text-ink transition hover:bg-surface-3 lg:flex lg:h-9 lg:w-auto lg:gap-2 lg:px-3.5 lg:text-[13px] lg:text-muted"
					onclick={() => (ui.palette = true)}
					aria-label="Search"
					aria-keyshortcuts="Control+K Meta+K"
				>
					<Icon name="search" size={17} />
					<span class="hidden lg:inline">Search</span>
					<kbd class="hidden font-sans text-xs text-faint lg:inline">⌘K</kbd>
				</button>
				<a
					href="/settings"
					aria-label="Settings"
					title="Settings"
					aria-current={page.url.pathname.startsWith('/settings') ? 'page' : undefined}
					class="flex h-9 shrink-0 items-center gap-2 rounded-full bg-surface-2/80 px-2.5 text-[13px] font-medium transition hover:bg-surface-3 aria-[current=page]:text-accent lg:px-3.5"
				>
					<Icon name="settings" size={19} />
					<span class="hidden lg:inline">Settings</span>
				</a>
			</div>
		</header>
	{/if}
	{#if !hub.connected}
		<div class="chrome sticky top-16 z-20 mx-auto -mb-2 flex w-fit items-center gap-2 rounded-full px-4 py-1.5 text-[13px] font-medium text-alert shadow-card" role="status">
			<Icon name="wifi-off" size={15} /> Reconnecting…
		</div>
	{/if}
	<main id="main" class="mx-auto max-w-6xl px-4 pt-4 {ui.kiosk ? 'pb-10' : 'pb-28 sm:pb-16'} sm:px-6">
		{@render children()}
	</main>
	{#if controlled}
		<Sheet bind:open={controlOpen} title={controlled.name} subtitle={stateLabel(controlled, hub.states[controlled.id])}>
			{#key controlled.id}<EntityControl entity={controlled} />{/key}
		</Sheet>
	{/if}
	<CommandPalette />
	<PersonPicker />
{/if}
<Toasts />
