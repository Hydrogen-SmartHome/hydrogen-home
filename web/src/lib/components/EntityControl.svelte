<script lang="ts">
	import { untrack } from 'svelte';
	import { hub } from '$lib/hub.svelte';
	import { brightnessPct, isActive, relativeTime, stateLabel, unavailable, entityIcon } from '$lib/format';
	import type { Entity } from '$lib/types';
	import Icon from './Icon.svelte';
	import Slider from './Slider.svelte';
	import ColorWheel from './ColorWheel.svelte';
	import ThermostatDial from './ThermostatDial.svelte';
	import History from './History.svelte';

	let { entity }: { entity: Entity } = $props();
	const brand = $derived(hub.deviceBrand(entity));
	const s = $derived(hub.states[entity.id]);
	const off = $derived(unavailable(s));
	const caps = $derived(entity.capabilities ?? {});
	const on = $derived(isActive(entity, s));

	// Limit commands while dragging: real lamps don't like 60 updates a second.
	function throttle<T>(fn: (v: T) => void, ms = 350) {
		let last = 0;
		let timer: ReturnType<typeof setTimeout> | null = null;
		return (v: T) => {
			const now = Date.now();
			if (timer) clearTimeout(timer);
			if (now - last >= ms) {
				last = now;
				fn(v);
			} else timer = setTimeout(() => ((last = Date.now()), fn(v)), ms - (now - last));
		};
	}

	// Captured once: commands flushed while the sheet closes must still reach this entity.
	// The layout keys this component by entity id.
	const { id, kind } = untrack(() => ({ id: entity.id, kind: entity.kind }));
	const call = (service: string, data: Record<string, any> = {}, optimistic?: { v?: any; a?: Record<string, any> }) =>
		hub.call(kind, service, id, data, optimistic);

	const setBrightness = throttle((pct: number) => {
		const b = Math.round((pct / 100) * 255);
		if (pct <= 0) call('turn_off', {}, { v: 'off' });
		else call('turn_on', { brightness: b }, { v: 'on', a: { brightness: b } });
	});

	// Start on the tab matching the light's current mode.
	let lightTab = $state<'white' | 'colour'>(untrack(() => (s?.a?.color_mode === 'hs' ? 'colour' : 'white')));
	const ct = $derived(caps.color_temp_k as [number, number] | undefined);

	const setPosition = throttle((p: number) => call('set_position', { position: p }, { v: p > 0 ? 'open' : 'closed', a: { position: p } }), 500);
	const setVolume = throttle((v: number) => call('set_volume', { volume: v / 100 }, { a: { volume: v / 100 } }), 300);
</script>

<div class="flex flex-col gap-5 pb-2">
	{#if entity.kind === 'light'}
		<div class="flex items-center justify-between">
			<div>
				<div class="text-[40px] leading-[48px] font-bold tracking-tight tabular">{stateLabel(entity, s)}</div>
				{#if s?.a?.color_mode === 'color_temp' && s?.a?.color_temp_k && on}
					<div class="text-sm text-muted tabular">{s.a.color_temp_k} K</div>
				{/if}
			</div>
			<button
				class="grid size-14 place-items-center rounded-full transition active:scale-95 {on ? 'bg-[#ffb800] text-white' : 'bg-surface-2 text-muted'}"
				aria-label={on ? 'Turn off' : 'Turn on'}
				aria-pressed={on}
				disabled={off}
				onclick={() => call(on ? 'turn_off' : 'turn_on', {}, { v: on ? 'off' : 'on' })}
			>
				<Icon name="power" size={24} />
			</button>
		</div>
		<div class="flex flex-col items-center gap-6 sm:flex-row sm:items-start sm:justify-center">
			{#if caps.brightness}
				<Slider
					label="Brightness"
					value={on ? (brightnessPct(s) ?? 100) : 0}
					min={0}
					disabled={off}
					fill={s?.a?.color_mode === 'hs' && s?.a?.hs ? `hsl(${s.a.hs[0]} ${s.a.hs[1]}% 62%)` : 'var(--warm)'}
					oninput={setBrightness}
					onchange={setBrightness}
				/>
			{/if}
			{#if ct || caps.color}
				<div class="flex w-full max-w-64 flex-col items-center gap-4">
					{#if ct && caps.color}
						<div class="flex w-full rounded-[9px] bg-surface-2 p-0.5" role="tablist" aria-label="Light mode">
							{#each ['white', 'colour'] as const as t (t)}
								<button
									role="tab"
									aria-selected={lightTab === t}
									class="flex-1 rounded-[7px] py-1 text-[13px] font-semibold capitalize transition {lightTab === t ? 'bg-segment text-ink shadow-[0_3px_8px_rgb(0_0_0/0.12),0_1px_1px_rgb(0_0_0/0.04)]' : 'text-ink'}"
									onclick={() => (lightTab = t)}>{t}</button
								>
							{/each}
						</div>
					{/if}
					{#if ct && (lightTab === 'white' || !caps.color)}
						<Slider
							label="Colour temperature"
							vertical={false}
							min={ct[0]}
							max={ct[1]}
							step={50}
							value={s?.a?.color_temp_k ?? Math.round((ct[0] + ct[1]) / 2)}
							background="linear-gradient(90deg, #ffa53d, #ffe6c4 45%, #f4f8ff 70%, #b7d3ff)"
							format={(v) => `${Math.round(v)} K`}
							disabled={off}
							onchange={(k) => call('turn_on', { color_temp_k: k }, { v: 'on', a: { color_temp_k: k, color_mode: 'color_temp' } })}
						/>
						<div class="flex w-full justify-between text-xs text-muted"><span>Warm</span><span>Cool</span></div>
					{:else if caps.color}
						<ColorWheel
							hs={s?.a?.hs ?? [30, 50]}
							onchange={(hs) => call('turn_on', { hs }, { v: 'on', a: { hs, color_mode: 'hs' } })}
						/>
					{/if}
				</div>
			{/if}
		</div>
	{:else if entity.kind === 'switch'}
		<div class="flex flex-col items-center gap-3 py-4">
			<button
				class="grid size-36 place-items-center rounded-full transition duration-200 {on ? 'bg-[#ffb800] text-white shadow-[0_0_48px_rgb(255_184_0/0.35)]' : 'bg-surface-2 text-muted'}"
				aria-pressed={on}
				aria-label={on ? 'Turn off' : 'Turn on'}
				disabled={off}
				onclick={() => call(on ? 'turn_off' : 'turn_on', {}, { v: on ? 'off' : 'on' })}
			>
				<Icon name={entityIcon(entity, s)} size={56} stroke={1.6} />
			</button>
			<div class="text-lg font-medium tabular">{stateLabel(entity, s)}</div>
		</div>
	{:else if entity.kind === 'cover'}
		<div class="flex items-center justify-center gap-8">
			{#if caps.position}
				<Slider
					label="Position"
					value={s?.a?.position ?? (s?.v === 'open' ? 100 : 0)}
					fill="#007aff"
					disabled={off}
					format={(v) => (v === 0 ? 'Closed' : `${Math.round(v)}% open`)}
					onchange={setPosition}
				/>
			{/if}
			<div class="flex flex-col gap-3">
				{#each [['open', 'arrow-up', 'Open'], ['stop', 'square', 'Stop'], ['close', 'arrow-down', 'Close']] as const as [svc, icon, label] (svc)}
					<button
						class="flex h-14 w-32 items-center gap-3 rounded-[16px] bg-surface-2 px-4 text-[15px] font-semibold transition active:scale-[0.97]"
						disabled={off}
						onclick={() => call(svc, {}, svc === 'stop' ? undefined : { v: svc === 'open' ? 'open' : 'closed', a: { position: svc === 'open' ? 100 : 0 } })}
					>
						<Icon name={icon} size={20} />{label}
					</button>
				{/each}
			</div>
		</div>
		<p class="text-center text-sm text-muted">{stateLabel(entity, s)}</p>
	{:else if entity.kind === 'lock'}
		{@const locked = s?.v === 'locked'}
		<div class="flex flex-col items-center gap-4 py-4">
			<button
				class="grid size-36 place-items-center rounded-full transition {locked ? 'bg-surface-2 text-ink' : 'bg-[#ff3b30] text-white shadow-[0_0_48px_rgb(255_59_48/0.3)]'}"
				aria-label={locked ? 'Unlock' : 'Lock'}
				disabled={off}
				onclick={() => call(locked ? 'unlock' : 'lock', {}, { v: locked ? 'unlocking' : 'locking' })}
			>
				<Icon name={locked ? 'lock' : 'unlock'} size={56} stroke={1.6} />
			</button>
			<div class="text-lg font-medium">{stateLabel(entity, s)}</div>
			<p class="text-sm text-muted">Tap to {locked ? 'unlock' : 'lock'}</p>
		</div>
	{:else if entity.kind === 'climate'}
		{@const modes = (caps.modes as string[] | undefined) ?? ['off', 'heat']}
		<ThermostatDial
			target={s?.a?.temperature ?? 20}
			current={s?.a?.current_temperature ?? null}
			min={caps.min_temp ?? 5}
			max={caps.max_temp ?? 30}
			step={caps.step ?? 0.5}
			heating={s?.a?.hvac_action === 'heating'}
			disabled={off || s?.v === 'off'}
			onchange={(t) => call('set_temperature', { temperature: t }, { a: { temperature: t } })}
		/>
		<div class="flex flex-wrap justify-center gap-2" role="radiogroup" aria-label="Mode">
			{#each modes as m (m)}
				<button
					role="radio"
					aria-checked={s?.v === m}
					class="flex items-center gap-2 rounded-full px-4 py-2 text-[15px] font-semibold capitalize transition {s?.v === m ? 'bg-[#ff9500] text-white' : 'bg-surface-2 text-ink'}"
					disabled={off}
					onclick={() => call('set_mode', { mode: m }, { v: m })}
				>
					<Icon name={m === 'off' ? 'power' : m === 'cool' ? 'snowflake' : m === 'heat' ? 'flame' : m === 'fan_only' ? 'fan' : 'sparkles'} size={16} />
					{m.replace('_', ' ')}
				</button>
			{/each}
		</div>
	{:else if entity.kind === 'media_player'}
		{@const playing = s?.v === 'playing'}
		<div class="flex flex-col gap-5">
			<div class="rounded-[16px] bg-surface-2 p-4">
				<div class="font-medium">{s?.a?.title ?? stateLabel(entity, s)}</div>
				{#if s?.a?.artist}<div class="text-sm text-muted">{s.a.artist}</div>{/if}
			</div>
			{#if !caps.remote}
				<div class="flex items-center justify-center gap-4">
					<button class="grid size-12 place-items-center rounded-full bg-surface-2" aria-label="Previous" disabled={off} onclick={() => call('previous')}><Icon name="skip-back" /></button>
					<button
						class="grid size-16 place-items-center rounded-full bg-ink text-bg transition active:scale-95"
						aria-label={playing ? 'Pause' : 'Play'}
						disabled={off}
						onclick={() => call(playing ? 'pause' : 'play', {}, { v: playing ? 'paused' : 'playing' })}
					>
						<Icon name={playing ? 'pause' : 'play'} size={26} />
					</button>
					<button class="grid size-12 place-items-center rounded-full bg-surface-2" aria-label="Next" disabled={off} onclick={() => call('next')}><Icon name="skip-forward" /></button>
				</div>
			{/if}
			{#if caps.volume}
				<div class="flex items-center gap-3">
					<button class="text-muted" aria-label={s?.a?.muted ? 'Unmute' : 'Mute'} onclick={() => call('mute', {}, { a: { muted: !s?.a?.muted } })}>
						<Icon name={s?.a?.muted ? 'mute' : 'volume'} />
					</button>
					<Slider label="Volume" vertical={false} value={Math.round((s?.a?.volume ?? 0) * 100)} fill="var(--accent)" disabled={off} oninput={setVolume} onchange={setVolume} />
				</div>
			{/if}
			{#if caps.sources?.length}
				<div class="flex flex-wrap gap-2">
					{#each caps.sources as src (src)}
						<button
							class="rounded-full px-3 py-1.5 text-sm {s?.a?.source === src ? 'bg-accent text-accent-ink' : 'bg-surface-2 text-ink'}"
							onclick={() => call('select_source', { source: src }, { a: { source: src } })}>{src}</button
						>
					{/each}
				</div>
			{/if}
			{#if caps.power !== false && (caps.wake !== false || s?.v === 'on')}
			<button class="self-center text-sm text-muted underline-offset-4 hover:underline" onclick={() => call(s?.v === 'off' ? 'turn_on' : 'turn_off', {}, { v: s?.v === 'off' ? 'on' : 'off' })}>
				Turn {s?.v === 'off' ? 'on' : 'off'}
			</button>
			{/if}
		</div>
	{:else}
		<div class="flex items-end gap-3">
			<div class="text-[48px] leading-none font-bold tracking-tight tabular">{stateLabel(entity, s)}</div>
		</div>
	{/if}

	{#if entity.kind === 'sensor' || entity.kind === 'binary_sensor' || entity.kind === 'climate'}
		<History {entity} />
	{/if}

	<footer class="flex items-center justify-between border-t border-line pt-3 text-[12px] text-muted">
		<span class="inline-flex items-center gap-2">
			{#if brand}<Icon name={brand} size={16} />{/if}
			{hub.deviceName(entity) ?? entity.integration}
		</span>
		{#if s}<span>Changed {relativeTime(s.c)}</span>{/if}
	</footer>
</div>
