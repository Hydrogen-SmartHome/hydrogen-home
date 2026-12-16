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
	import Icon from '$lib/components/Icon.svelte';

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
			if (!hub.config?.onboarded && hub.user?.is_admin) return goto('/onboarding', { replaceState: true });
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
		try {
			wakeLock = await (navigator as any).wakeLock?.request('screen');
		} catch {
			/* not supported or denied */
		}
	}

	onMount(() => {
		const kiosk = page.url.searchParams.has('kiosk') || sessionStorage.getItem('h2.kiosk') === '1';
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
	{#if !ui.kiosk}
		<header class="sticky top-0 z-30 border-b border-transparent bg-bg/85 backdrop-blur-md">
			<nav class="mx-auto flex h-16 max-w-6xl items-center gap-2 px-4 sm:px-6" aria-label="Main">
				<a href="/" class="mr-auto flex items-center gap-2.5 rounded-xl font-semibold tracking-tight" aria-label="Hydrogen home">
					<img src="/icon.svg" alt="" class="size-8" />
					<span class="hidden sm:inline">{hub.config?.location?.name ?? 'Hydrogen'}</span>
				</a>
				<button
					class="flex h-10 items-center gap-2 rounded-full bg-surface px-4 text-sm text-muted shadow-card transition hover:text-ink"
					onclick={() => (ui.palette = true)}
					aria-keyshortcuts="Control+K Meta+K"
				>
					<Icon name="search" size={17} />
					<span class="hidden sm:inline">Search</span>
					<kbd class="hidden rounded-md bg-surface-2 px-1.5 text-xs md:inline">⌘K</kbd>
				</button>
				<a href="/automations" class="grid size-10 place-items-center rounded-full text-muted transition hover:bg-surface hover:text-ink" aria-label="Automations" aria-current={page.url.pathname.startsWith('/automations') ? 'page' : undefined}>
					<Icon name="bot" />
				</a>
				<a href="/settings" class="grid size-10 place-items-center rounded-full text-muted transition hover:bg-surface hover:text-ink" aria-label="Settings" aria-current={page.url.pathname.startsWith('/settings') ? 'page' : undefined}>
					<Icon name="settings" />
				</a>
			</nav>
		</header>
	{/if}
	{#if !hub.connected}
		<div class="sticky top-16 z-20 mx-auto -mb-2 flex w-fit items-center gap-2 rounded-full bg-alert-soft px-4 py-1.5 text-sm font-medium text-alert" role="status">
			<Icon name="wifi-off" size={16} /> Reconnecting…
		</div>
	{/if}
	<main id="main" class="mx-auto max-w-6xl px-4 pt-4 pb-16 sm:px-6">
		{@render children()}
	</main>
	{#if controlled}
		<Sheet bind:open={controlOpen} title={controlled.name} subtitle={stateLabel(controlled, hub.states[controlled.id])}>
			{#key controlled.id}<EntityControl entity={controlled} />{/key}
		</Sheet>
	{/if}
	<CommandPalette />
{/if}
<Toasts />
