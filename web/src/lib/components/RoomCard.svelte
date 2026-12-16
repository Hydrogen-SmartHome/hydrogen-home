<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { areaIcon, formatNumber, roomSummary } from '$lib/format';
	import type { Area } from '$lib/types';
	import Icon from './Icon.svelte';

	let { area }: { area: Area } = $props();
	const entities = $derived(hub.entitiesIn(area.id));
	const sum = $derived(roomSummary(entities, hub.states));
	const lights = $derived(entities.filter((e) => e.kind === 'light' && hub.states[e.id]?.v !== 'unavailable'));
	const anyOn = $derived(sum.lightsOn > 0);

	function toggleLights(e: MouseEvent) {
		e.preventDefault();
		e.stopPropagation();
		const ids = lights.map((l) => l.id);
		hub.call('light', anyOn ? 'turn_off' : 'turn_on', ids, {}, { v: anyOn ? 'off' : 'on' });
	}
</script>

<div
	class="group relative flex min-h-36 flex-col justify-between gap-4 rounded-[28px] bg-surface p-5 shadow-card transition duration-200 ease-out has-[a:hover]:-translate-y-0.5 has-[a:hover]:shadow-[0_6px_24px_rgb(0_0_0/0.08)] has-[a:active]:scale-[0.985]"
>
	<!-- Stretched link: the whole card opens the room, the light chip stays its own button. -->
	<a
		href="/room/{area.id}"
		class="absolute inset-0 z-0 rounded-[28px]"
		aria-label="{area.name}{sum.temperature !== null ? `, ${sum.temperature.toFixed(1)} degrees` : ''}, {sum.lightsOn} of {sum.lights} lights on{sum.open.length ? `, ${sum.open.join(', ')} open` : ''}"
	></a>
	<div class="pointer-events-none flex items-start justify-between gap-3">
		<div class="flex min-w-0 items-center gap-3">
			<span class="grid size-11 shrink-0 place-items-center rounded-2xl bg-surface-2 text-muted"><Icon name={areaIcon(area.name, area.icon)} size={22} /></span>
			<div class="min-w-0">
				<h2 class="truncate text-[17px] font-semibold tracking-tight">{area.name}</h2>
				<p class="truncate text-sm text-muted">
					{#if sum.media}{sum.media}{:else if sum.climate}{sum.climate}{:else}{entities.length} {entities.length === 1 ? 'device' : 'devices'}{/if}
				</p>
			</div>
		</div>
		{#if sum.temperature !== null}
			<div class="text-right">
				<div class="text-2xl font-semibold tracking-tight tabular">{sum.temperature.toFixed(1)}°</div>
				{#if sum.humidity !== null}<div class="text-xs text-muted tabular">{formatNumber(sum.humidity, '%')} humidity</div>{/if}
			</div>
		{/if}
	</div>

	<div class="pointer-events-none flex flex-wrap items-center gap-2">
		{#if lights.length}
			<button
				class="pointer-events-auto relative z-10 flex h-9 items-center gap-1.5 rounded-full px-3 text-sm font-medium transition {anyOn ? 'bg-warm-soft text-warm-ink' : 'bg-surface-2 text-muted'}"
				aria-label="{anyOn ? 'Turn off' : 'Turn on'} all lights in {area.name}"
				aria-pressed={anyOn}
				onclick={toggleLights}
			>
				<Icon name="bulb" size={16} />
				<span class="tabular">{sum.lightsOn ? `${sum.lightsOn} on` : 'Off'}</span>
			</button>
		{/if}
		{#each sum.open as name (name)}
			<span class="flex h-9 items-center gap-1.5 rounded-full bg-alert-soft px-3 text-sm font-medium text-alert">
				<Icon name="window" size={16} />{name} open
			</span>
		{/each}
		{#if sum.unlocked}
			<span class="flex h-9 items-center gap-1.5 rounded-full bg-alert-soft px-3 text-sm font-medium text-alert"><Icon name="unlock" size={16} />Unlocked</span>
		{/if}
		{#if sum.motion}
			<span class="flex h-9 items-center gap-1.5 rounded-full bg-accent-soft px-3 text-sm font-medium text-accent"><Icon name="motion" size={16} />Motion</span>
		{/if}
	</div>
</div>
