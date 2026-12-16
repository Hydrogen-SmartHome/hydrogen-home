<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import type { Entity, Kind } from '$lib/types';

	let {
		value = $bindable(''),
		kinds,
		label,
		id,
		onchange
	}: { value: string; kinds?: Kind[]; label: string; id: string; onchange?: (e: Entity | undefined) => void } = $props();

	const groups = $derived.by(() => {
		const list = Object.values(hub.entities).filter((e) => !kinds || kinds.includes(e.kind));
		const byArea = new Map<string, Entity[]>();
		for (const e of list) {
			const name = hub.areas.find((a) => a.id === e.area)?.name ?? 'No room';
			byArea.set(name, [...(byArea.get(name) ?? []), e]);
		}
		return [...byArea.entries()].sort(([a], [b]) => (a === 'No room' ? 1 : b === 'No room' ? -1 : a.localeCompare(b)));
	});
</script>

<label class="block text-sm font-medium" for={id}>{label}</label>
<select
	{id}
	bind:value
	onchange={() => onchange?.(hub.entities[value])}
	class="mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3 {value ? '' : 'text-muted'}"
>
	<option value="" disabled>Choose a device…</option>
	{#each groups as [area, list] (area)}
		<optgroup label={area}>
			{#each list as e (e.id)}<option value={e.id}>{e.name}</option>{/each}
		</optgroup>
	{/each}
</select>
