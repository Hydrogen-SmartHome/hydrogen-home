<script lang="ts">
	import type { Snippet } from 'svelte';
	import Icon from './Icon.svelte';

	let {
		open = $bindable(false),
		title,
		subtitle = '',
		children,
		wide = false
	}: { open: boolean; title: string; subtitle?: string; children: Snippet; wide?: boolean } = $props();

	let dialog: HTMLDialogElement;

	$effect(() => {
		if (open && !dialog.open) dialog.showModal();
		if (!open && dialog.open) dialog.close();
	});
</script>

<!-- Native <dialog>: focus trapping, Escape and an inert background come for free. -->
<dialog
	bind:this={dialog}
	onclose={() => (open = false)}
	onclick={(e) => e.target === dialog && (open = false)}
	aria-labelledby="sheet-title"
	class="sheet m-0 mt-auto w-full max-w-none bg-transparent p-0 text-ink backdrop:bg-black/35 backdrop:backdrop-blur-[2px] sm:m-auto sm:w-[calc(100%-2rem)] {wide ? 'sm:max-w-2xl' : 'sm:max-w-md'}"
>
	{#if open}
		<div class="max-h-[92dvh] overflow-y-auto rounded-t-[28px] bg-surface pb-[max(1.25rem,env(safe-area-inset-bottom))] shadow-pop sm:rounded-[28px]">
			<div class="sticky top-0 z-10 flex items-start gap-3 bg-surface/95 px-5 pt-4 pb-2 backdrop-blur sm:pt-5">
				<div class="mx-auto mb-1 h-1 w-9 rounded-full bg-surface-3 sm:hidden" aria-hidden="true"></div>
			</div>
			<header class="flex items-start gap-3 px-5 pb-3">
				<div class="min-w-0 flex-1">
					<h2 id="sheet-title" class="truncate text-lg font-semibold tracking-tight">{title}</h2>
					{#if subtitle}<p class="truncate text-sm text-muted">{subtitle}</p>{/if}
				</div>
				<button
					class="grid size-9 place-items-center rounded-full bg-surface-2 text-muted transition hover:text-ink"
					onclick={() => (open = false)}
					aria-label="Close"
				>
					<Icon name="x" size={18} />
				</button>
			</header>
			<div class="px-5">{@render children()}</div>
		</div>
	{/if}
</dialog>

<style>
	.sheet[open] {
		animation: rise 220ms var(--ease-out-soft, ease-out);
	}
	.sheet[open]::backdrop {
		animation: fade 220ms ease-out;
	}
	@keyframes rise {
		from {
			transform: translateY(24px);
			opacity: 0.4;
		}
	}
	@keyframes fade {
		from {
			opacity: 0;
		}
	}
</style>
