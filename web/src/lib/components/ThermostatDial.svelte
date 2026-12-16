<script lang="ts">
	import { onDestroy } from 'svelte';
	// 270° dial: drag the knob, use the buttons, or the arrow keys.
	let {
		target,
		current = null,
		min = 5,
		max = 30,
		step = 0.5,
		heating = false,
		disabled = false,
		onchange
	}: {
		target: number;
		current?: number | null;
		min?: number;
		max?: number;
		step?: number;
		heating?: boolean;
		disabled?: boolean;
		onchange: (v: number) => void;
	} = $props();

	let svg: SVGSVGElement;
	let local = $state<number | null>(null);
	let dragging = false;
	const shown = $derived(local ?? target);
	const START = 135;
	const SWEEP = 270;
	const R = 84;

	const angle = (v: number) => START + ((v - min) / (max - min)) * SWEEP;
	const point = (deg: number, r = R) => {
		const a = (deg * Math.PI) / 180;
		return { x: 100 + r * Math.cos(a), y: 100 + r * Math.sin(a) };
	};
	function arc(from: number, to: number) {
		const a = point(from);
		const b = point(to);
		const large = to - from > 180 ? 1 : 0;
		return `M ${a.x} ${a.y} A ${R} ${R} 0 ${large} 1 ${b.x} ${b.y}`;
	}
	const knob = $derived(point(angle(shown)));
	const snap = (v: number) => Math.min(max, Math.max(min, Math.round(v / step) * step));

	function fromPointer(e: PointerEvent) {
		const r = svg.getBoundingClientRect();
		const dx = e.clientX - (r.left + r.width / 2);
		const dy = e.clientY - (r.top + r.height / 2);
		let deg = (Math.atan2(dy, dx) * 180) / Math.PI;
		if (deg < 0) deg += 360;
		let rel = deg - START;
		if (rel < 0) rel += 360;
		if (rel > SWEEP) rel = rel - SWEEP > (360 - SWEEP) / 2 ? 0 : SWEEP;
		return snap(min + (rel / SWEEP) * (max - min));
	}

	// Rapid taps are batched into one command; closing the sheet sends what's pending.
	let commitTimer: ReturnType<typeof setTimeout>;
	let pending: number | null = null;
	function flush() {
		clearTimeout(commitTimer);
		if (pending === null) return;
		const v = pending;
		pending = null;
		onchange(v);
		setTimeout(() => (local = null), 1500);
	}
	function nudge(d: number) {
		local = snap(shown + d);
		pending = local;
		clearTimeout(commitTimer);
		commitTimer = setTimeout(flush, 500);
	}
	onDestroy(flush);
</script>

<div class="flex flex-col items-center">
	<div class="relative w-full max-w-72">
		<svg
			bind:this={svg}
			viewBox="0 0 200 200"
			class="w-full touch-none select-none {disabled ? 'opacity-50' : ''}"
			role="slider"
			tabindex={disabled ? -1 : 0}
			aria-label="Target temperature"
			aria-valuemin={min}
			aria-valuemax={max}
			aria-valuenow={shown}
			aria-valuetext="{shown} degrees"
			onpointerdown={(e) => {
				if (disabled) return;
				svg.setPointerCapture(e.pointerId);
				dragging = true;
				local = fromPointer(e);
			}}
			onpointermove={(e) => dragging && (local = fromPointer(e))}
			onpointerup={() => {
				if (!dragging) return;
				dragging = false;
				if (local !== null) onchange(local);
				setTimeout(() => (local = null), 1500);
			}}
			onkeydown={(e) => {
				if (e.key === 'ArrowUp' || e.key === 'ArrowRight') nudge(step);
				else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') nudge(-step);
				else return;
				e.preventDefault();
			}}
		>
			<path d={arc(START, START + SWEEP)} stroke="var(--surface-2)" stroke-width="14" fill="none" stroke-linecap="round" />
			<path
				d={arc(START, Math.max(START + 0.01, angle(shown)))}
				stroke={heating ? '#ff9500' : 'var(--accent)'}
				stroke-width="14"
				fill="none"
				stroke-linecap="round"
			/>
			{#if current !== null}
				{@const c = point(angle(Math.min(max, Math.max(min, current))), R)}
				<circle cx={c.x} cy={c.y} r="3" fill="var(--text)" opacity="0.55" />
			{/if}
			<circle cx={knob.x} cy={knob.y} r="12" fill="white" stroke="rgb(0 0 0 / 0.1)" />
		</svg>
		<div class="pointer-events-none absolute inset-0 flex flex-col items-center justify-center">
			<span class="text-[13px] font-semibold {heating ? 'text-warm-ink' : 'text-muted'}">{heating ? 'Heating to' : 'Target'}</span>
			<span class="text-[56px] leading-[64px] font-light tracking-tight tabular">{shown.toFixed(step < 1 ? 1 : 0)}°</span>
			{#if current !== null}<span class="text-sm text-muted tabular">Now {current.toFixed(1)}°</span>{/if}
		</div>
	</div>
	<div class="relative z-10 -mt-6 flex gap-4">
		<button class="grid size-12 place-items-center rounded-full bg-surface-2 text-2xl font-medium" aria-label="Lower by {step}°" {disabled} onclick={() => nudge(-step)}>−</button>
		<button class="grid size-12 place-items-center rounded-full bg-surface-2 text-2xl font-medium" aria-label="Raise by {step}°" {disabled} onclick={() => nudge(step)}>+</button>
	</div>
</div>
