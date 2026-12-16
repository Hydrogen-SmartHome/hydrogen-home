<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { post, ApiError } from '$lib/api';

	let username = $state('');
	let password = $state('');
	let error = $state('');
	let busy = $state(false);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = '';
		try {
			await post('/auth/login', { username, password });
			const next = page.url.searchParams.get('next');
			// Only follow same-site paths.
			location.href = next && next.startsWith('/') && !next.startsWith('//') ? next : '/';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Hydrogen is unreachable';
			busy = false;
		}
	}
</script>

<svelte:head><title>Sign in · Hydrogen</title></svelte:head>

<main id="main" class="grid min-h-dvh place-items-center p-4">
	<form onsubmit={submit} class="w-full max-w-sm rounded-[28px] bg-surface p-8 shadow-card" aria-describedby={error ? 'login-error' : undefined}>
		<img src="/assets/hydrogen-180.png" alt="" class="rounded-xl size-12" />
		<h1 class="mt-5 text-2xl font-semibold tracking-tight">Welcome home</h1>
		<p class="mt-1 text-muted">Sign in to Hydrogen.</p>
		<label class="mt-6 block text-sm font-medium" for="u">Username</label>
		<input id="u" bind:value={username} autocomplete="username" required class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 outline-none focus:ring-2 focus:ring-accent" />
		<label class="mt-4 block text-sm font-medium" for="p">Password</label>
		<input id="p" type="password" bind:value={password} autocomplete="current-password" required class="mt-1.5 h-12 w-full rounded-2xl bg-surface-2 px-4 outline-none focus:ring-2 focus:ring-accent" />
		{#if error}<p id="login-error" class="mt-4 text-sm font-medium text-alert" role="alert">{error}</p>{/if}
		<button disabled={busy} class="mt-6 h-12 w-full rounded-full bg-accent font-semibold text-accent-ink transition active:scale-[0.98] disabled:opacity-60">
			{busy ? 'Signing in…' : 'Sign in'}
		</button>
	</form>
</main>
