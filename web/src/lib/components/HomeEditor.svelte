<script lang="ts">
	import Icon from './Icon.svelte';
	let {save,cancel,reset,restore,removed}: {
		save:()=>void; cancel:()=>void; reset:()=>void; restore:(id:string)=>void;
		removed: {key:string;label:string}[];
	} = $props();
</script>

<div class="sticky top-16 z-20 mb-6 rounded-2xl bg-surface p-2 shadow-card" role="toolbar" aria-label="Edit dashboard">
	<div class="flex flex-wrap items-center gap-1">
		<strong class="mr-auto px-2 text-sm">Editing Home</strong>
		<button class="min-h-10 px-2 text-sm text-accent" onclick={reset} aria-label="Reset layout">Reset</button>
		<button class="min-h-10 px-2 text-sm" onclick={cancel}>Cancel</button>
		<button class="h-10 rounded-full bg-accent px-4 text-sm font-semibold text-accent-ink" onclick={save}>Save</button>
	</div>
	{#if removed.length}
		<div class="flex gap-2 overflow-auto pt-1">
			{#each removed as item (item.key)}
				<button class="flex min-h-10 shrink-0 items-center gap-1 rounded-full bg-accent-soft px-3 text-sm text-accent"
					aria-label={'Add back '+item.label} onclick={()=>restore(item.key)}>
					<Icon name="plus" size={16}/> {item.label}
				</button>
			{/each}
		</div>
	{/if}
</div>
