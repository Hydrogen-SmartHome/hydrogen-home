<script lang="ts">
	import { hub } from '$lib/hub.svelte';
	import { entityIcon, isActive, stateLabel, toggleable, unavailable } from '$lib/format';
	import type { Entity } from '$lib/types';
	import Icon from './Icon.svelte';

	let { entity, onopen }: { entity: Entity; onopen: (e: Entity) => void } = $props();
	const s = $derived(hub.states[entity.id]);
	const active = $derived(isActive(entity, s));
	const off = $derived(unavailable(s));
	const tint = $derived(
		!active || off
			? ''
			: entity.kind === 'light' || entity.kind === 'switch' || entity.kind === 'climate'
				? 'bg-warm-soft'
				: entity.kind === 'lock' || (entity.kind === 'binary_sensor' && ['door', 'window', 'garage_door', 'smoke', 'moisture'].includes(entity.device_class ?? ''))
					? 'bg-alert-soft'
					: 'bg-accent-soft'
	);
	const iconTone = $derived(
		off ? 'text-faint' : !active ? 'text-muted' : tint === 'bg-warm-soft' ? 'text-warm' : tint === 'bg-alert-soft' ? 'text-alert' : 'text-accent'
	);
	const glow = $derived(
		entity.kind === 'light' && active && s?.a?.color_mode === 'hs' && s?.a?.hs ? `color: hsl(${s.a.hs[0]} ${Math.max(45, s.a.hs[1])}% 52%)` : ''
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
		class="flex h-[7.5rem] w-full flex-col justify-between rounded-3xl p-4 text-left shadow-card transition duration-150 ease-out active:scale-[0.97] {tint || 'bg-surface'} {off ? 'opacity-60' : ''}"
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
		<span class="grid size-10 place-items-center rounded-2xl {active && !off ? 'bg-surface/70' : 'bg-surface-2'} {iconTone}" style={glow}>
			{#if off}<Icon name="wifi-off" size={20} />{:else}<Icon name={entityIcon(entity, s)} size={22} />{/if}
		</span>
		<span class="min-w-0">
			<span class="block truncate text-[15px] leading-tight font-medium">{entity.name}</span>
			<span class="block truncate text-sm leading-tight tabular {active && !off ? 'text-ink/70' : 'text-muted'}">{stateLabel(entity, s)}</span>
		</span>
	</button>
	{#if toggleable(entity) && !off}
		<button
			class="absolute top-3 right-3 grid size-8 place-items-center rounded-full text-muted opacity-70 transition hover:bg-surface-2 hover:opacity-100 focus-visible:opacity-100"
			aria-label="More controls for {entity.name}"
			onclick={() => onopen(entity)}
		>
			<Icon name="chevron-right" size={18} />
		</button>
	{/if}
</div>
