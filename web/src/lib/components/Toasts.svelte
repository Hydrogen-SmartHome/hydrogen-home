<script lang="ts">
	import { toasts, dismiss } from '$lib/toast.svelte';
</script>

<div class="pointer-events-none fixed inset-x-0 bottom-[calc(env(safe-area-inset-bottom)+4.5rem)] sm:bottom-6 z-50 flex flex-col items-center gap-2 px-4" role="status" aria-live="polite">
	{#each toasts as t (t.id)}
		<button
			class="toast pointer-events-auto max-w-md rounded-full px-5 py-3 text-left text-[15px] font-semibold shadow-pop {t.tone === 'error' ? 'bg-[#ff3b30] text-white' : 'chrome text-ink'}"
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
