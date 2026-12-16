<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { entityIcon, isActive, stateLabel, toggleable, unavailable } from '$lib/format';
	import type { Entity } from '$lib/types';
	import Icon from './Icon.svelte';

	let { entity, onopen }: { entity: Entity; onopen: (e: Entity) => void } = $props();
	const s = $derived(hub.states[entity.id]);
	const brand = $derived(hub.deviceBrand(entity));
	const active = $derived(isActive(entity, s));
	const off = $derived(unavailable(s));
	// Like the Home app: an "on" accessory turns into a solid white tile with a coloured glyph.
	const alerting = $derived(
		entity.kind === 'lock' || (entity.kind === 'binary_sensor' && ['door', 'window', 'garage_door', 'opening', 'smoke', 'moisture'].includes(entity.device_class ?? ''))
	);
	const glyphBg = $derived(
		!active || off
			? ''
			: entity.kind === 'light' && s?.a?.color_mode === 'hs' && s?.a?.hs
				? `background: hsl(${s.a.hs[0]} ${Math.max(55, s.a.hs[1])}% 55%)`
				: entity.kind === 'light' || entity.kind === 'switch'
					? 'background: #ffb800'
					: entity.kind === 'climate'
						? 'background: #ff9500'
						: alerting
							? 'background: #ff3b30'
							: 'background: #007aff'
	);
	// Tap toggles lights and switches; everything else (and long-press) opens controls.
	let pressTimer: ReturnType<typeof setTimeout> | null = null;
	let longPressed = false;
	function press() {
		longPressed = false;
		pressTimer = setTimeout(() => {
			longPressed = true;
			navigator.vibrate?.(8);
			onopen(entity);
		}, 450);
	}
	function release() {
		if (pressTimer) clearTimeout(pressTimer);
	}
	function click() {
		if (longPressed) return;
		if (toggleable(entity) && !off) {
			hub.call(entity.kind, active ? 'turn_off' : 'turn_on', entity.id, {}, { v: active ? 'off' : 'on' });
		} else onopen(entity);
	}
</script>

<div class="group relative">
	<button
		class="flex h-[6.75rem] w-full flex-col items-start justify-between rounded-[20px] p-3.5 text-left sm:h-[4.5rem] sm:flex-row sm:items-center sm:justify-start sm:gap-3 sm:py-3 sm:pr-10 sm:pl-3 transition duration-200 ease-out active:scale-[0.96] {active && !off
			? 'bg-tile-on text-tile-on-ink shadow-[0_2px_14px_rgb(0_0_0/0.10)]'
			: 'glass text-tile-ink'} {off ? 'opacity-55' : ''}"
		aria-pressed={toggleable(entity) ? active : undefined}
		aria-label="{entity.name}, {stateLabel(entity, s)}{toggleable(entity) ? ', tap to toggle' : ''}"
		onpointerdown={press}
		onpointerup={release}
		onpointerleave={release}
		oncontextmenu={(e) => {
			e.preventDefault();
			onopen(entity);
		}}
		onclick={click}
	>
		<span
			class="relative grid size-10 shrink-0 place-items-center rounded-full transition-colors duration-200 {glyphBg ? 'text-white' : 'bg-tile-glyph text-tile-muted'}"
			style={glyphBg}
		>
			{#if brand}
				<Icon name={brand} size={23} />
				{#if off}
					<span class="absolute -bottom-1 -right-1 rounded-full bg-tile-glyph p-1"><Icon name="wifi-off" size={12} /></span>
				{/if}
			{:else}
				<Icon name={off ? 'wifi-off' : entityIcon(entity, s)} size={20} stroke={2.1} />
			{/if}
		</span>
		<span class="max-w-full min-w-0">
			<span class="block truncate text-[15px] leading-5 font-semibold">{entity.name}</span>
			<span class="block truncate text-[13px] leading-[18px] tabular {active && !off ? (alerting ? 'font-medium text-[#d70015]' : 'text-tile-on-muted') : 'text-tile-muted'}">{stateLabel(entity, s)}</span>
		</span>
	</button>
	{#if toggleable(entity) && !off}
		<button
			class="absolute top-2.5 right-2.5 grid size-8 sm:top-1/2 sm:right-2 sm:-translate-y-1/2 place-items-center rounded-full opacity-60 transition hover:bg-black/5 hover:opacity-100 focus-visible:opacity-100 {active ? 'text-tile-on-muted' : 'text-tile-muted'}"
			aria-label="More controls for {entity.name}"
			onclick={() => onopen(entity)}
		>
			<Icon name="chevron-right" size={17} />
		</button>
	{/if}
</div>
