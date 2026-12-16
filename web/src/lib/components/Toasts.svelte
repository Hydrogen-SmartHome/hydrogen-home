<script lang="ts">
	import { toasts, dismiss } from '$lib/toast.svelte';
</script>

<div class="pointer-events-none fixed inset-x-0 bottom-[max(1rem,env(safe-area-inset-bottom))] z-50 flex flex-col items-center gap-2 px-4" role="status" aria-live="polite">
	{#each toasts as t (t.id)}
		<button
			class="toast pointer-events-auto max-w-md rounded-2xl px-4 py-3 text-left text-sm font-medium shadow-pop {t.tone === 'error' ? 'bg-alert text-white' : 'bg-ink text-bg'}"
			onclick={() => dismiss(t.id)}
		>
			{t.text}
		</button>
	{/each}
</div>

<style>
	.toast {
		animation: in 200ms var(--ease-out-soft, ease-out);
	}
	@keyframes in {
		from {
			transform: translateY(12px);
			opacity: 0;
		}
	}
</style>
