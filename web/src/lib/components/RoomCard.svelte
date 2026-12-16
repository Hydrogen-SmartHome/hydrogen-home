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
	class="glass group relative flex min-h-40 flex-col justify-between gap-4 rounded-[24px] p-4 text-tile-ink transition duration-300 ease-out has-[a:hover]:shadow-[0_8px_30px_rgb(0_0_0/0.10)] has-[a:active]:scale-[0.98]"
>
	<!-- Stretched link: the whole card opens the room, the light chip stays its own button. -->
	<a
		href="/room/{area.id}"
		class="absolute inset-0 z-0 rounded-[24px]"
		aria-label="{area.name}{sum.temperature !== null ? `, ${sum.temperature.toFixed(1)} degrees` : ''}, {sum.lightsOn} of {sum.lights} lights on{sum.open.length ? `, ${sum.open.join(', ')} open` : ''}"
	></a>
	<div class="pointer-events-none flex items-start justify-between gap-3">
		<div class="flex min-w-0 items-center gap-3">
			<span class="grid size-10 shrink-0 place-items-center rounded-full bg-tile-glyph text-tile-muted"><Icon name={areaIcon(area.name, area.icon)} size={20} /></span>
			<div class="min-w-0">
				<h2 class="truncate text-[17px] leading-[22px] font-semibold">{area.name}</h2>
				<p class="truncate text-[13px] text-tile-muted">
					{#if sum.media}{sum.media}{:else if sum.climate}{sum.climate}{:else}{entities.length} {entities.length === 1 ? 'accessory' : 'accessories'}{/if}
				</p>
			</div>
		</div>
		{#if sum.temperature !== null}
			<div class="text-right">
				<div class="text-[28px] leading-8 font-light tracking-tight tabular">{sum.temperature.toFixed(1)}°</div>
				{#if sum.humidity !== null}<div class="text-[12px] text-tile-muted tabular">{formatNumber(sum.humidity, '%')} humidity</div>{/if}
			</div>
		{/if}
	</div>

	<div class="pointer-events-none flex flex-wrap items-center gap-1.5">
		{#if lights.length}
			<button
				class="pointer-events-auto relative z-10 flex h-8 items-center gap-1.5 rounded-full px-3 text-[13px] font-semibold transition duration-200 active:scale-95 {anyOn
					? 'bg-tile-on text-tile-on-ink shadow-[0_1px_6px_rgb(0_0_0/0.12)]'
					: 'bg-tile-glyph text-tile-muted'}"
				aria-label="{anyOn ? 'Turn off' : 'Turn on'} all lights in {area.name}"
				aria-pressed={anyOn}
				onclick={toggleLights}
			>
				<Icon name="bulb" size={15} stroke={2.2} class={anyOn ? 'text-[#ffb800]' : ''} />
				<span class="tabular">{sum.lightsOn ? `${sum.lightsOn} on` : 'Off'}</span>
			</button>
		{/if}
		{#each sum.open as name (name)}
			<span class="flex h-8 items-center gap-1.5 rounded-full bg-tile-on px-3 text-[13px] font-semibold text-[#d70015]">
				<Icon name="window" size={15} />{name} open
			</span>
		{/each}
		{#if sum.unlocked}
			<span class="flex h-8 items-center gap-1.5 rounded-full bg-tile-on px-3 text-[13px] font-semibold text-[#d70015]"><Icon name="unlock" size={15} />Unlocked</span>
		{/if}
		{#if sum.motion}
			<span class="flex h-8 items-center gap-1.5 rounded-full bg-tile-glyph px-3 text-[13px] font-semibold"><Icon name="motion" size={15} class="text-accent" />Motion</span>
		{/if}
	</div>
</div>
