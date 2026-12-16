<script lang="ts">
	// A large, touch-first slider (vertical pill or horizontal track) with full keyboard support.
	let {
		value,
		min = 0,
		max = 100,
		step = 1,
		label,
		vertical = true,
		fill = 'var(--warm)',
		track = 'var(--surface-3)',
		background = '',
		format = (v: number) => `${Math.round(v)}%`,
		disabled = false,
		oninput,
		onchange
	}: {
		value: number;
		min?: number;
		max?: number;
		step?: number;
		label: string;
		vertical?: boolean;
		fill?: string;
		track?: string;
		/** CSS background for the whole track (gradients); disables the fill. */
		background?: string;
		format?: (v: number) => string;
		disabled?: boolean;
		/** Fires while dragging (throttle on the caller side if needed). */
		oninput?: (v: number) => void;
		/** Fires once when the gesture ends or a key is pressed. */
		onchange?: (v: number) => void;
	} = $props();

	let el: HTMLDivElement;
	let dragging = $state(false);
	let local = $state<number | null>(null);
	const shown = $derived(local ?? value);
	const pct = $derived(((shown - min) / (max - min)) * 100);

	function fromPointer(e: PointerEvent): number {
		const r = el.getBoundingClientRect();
		const t = vertical ? 1 - (e.clientY - r.top) / r.height : (e.clientX - r.left) / r.width;
		const raw = min + Math.min(1, Math.max(0, t)) * (max - min);
		return Math.round(raw / step) * step;
	}

	function down(e: PointerEvent) {
		if (disabled) return;
		el.setPointerCapture(e.pointerId);
		dragging = true;
		local = fromPointer(e);
		oninput?.(local);
	}
	function move(e: PointerEvent) {
		if (!dragging) return;
		const v = fromPointer(e);
		if (v !== local) {
			local = v;
			oninput?.(v);
		}
	}
	function up() {
		if (!dragging) return;
		dragging = false;
		if (local !== null) onchange?.(local);
		// Keep showing our value until the server confirms it.
		setTimeout(() => (local = null), 1200);
	}
	function key(e: KeyboardEvent) {
		if (disabled) return;
		const big = (max - min) / 10;
		const deltas: Record<string, number> = {
			ArrowUp: step, ArrowRight: step, ArrowDown: -step, ArrowLeft: -step,
			PageUp: big, PageDown: -big
		};
		let v: number | null = null;
		if (e.key in deltas) v = shown + deltas[e.key] * (e.shiftKey ? 10 : 1);
		else if (e.key === 'Home') v = min;
		else if (e.key === 'End') v = max;
		if (v === null) return;
		e.preventDefault();
		v = Math.min(max, Math.max(min, v));
		local = v;
		onchange?.(v);
		setTimeout(() => (local = null), 1200);
	}
</script>

<div
	bind:this={el}
	role="slider"
	tabindex={disabled ? -1 : 0}
	aria-label={label}
	aria-valuemin={min}
	aria-valuemax={max}
	aria-valuenow={Math.round(shown)}
	aria-valuetext={format(shown)}
	aria-orientation={vertical ? 'vertical' : 'horizontal'}
	aria-disabled={disabled}
	class="relative touch-none overflow-hidden select-none {vertical ? 'h-72 w-[7.5rem] rounded-[38px]' : 'h-12 w-full rounded-[16px]'} {disabled ? 'opacity-50' : 'cursor-pointer'}"
	style="background: {background || track}"
	onpointerdown={down}
	onpointermove={move}
	onpointerup={up}
	onpointercancel={up}
	onkeydown={key}
>
	{#if !background}
		<div
			class="absolute {vertical ? 'inset-x-0 bottom-0' : 'inset-y-0 left-0'} {dragging ? '' : 'transition-[height,width] duration-300 ease-out-soft'}"
			style="background: {fill}; {vertical ? `height: ${pct}%` : `width: ${pct}%`}"
		></div>
	{:else}
		<div
			class="absolute top-1/2 size-9 -translate-1/2 rounded-full border-[3px] border-white shadow-lg {dragging ? '' : 'transition-[left] duration-200 ease-out'}"
			style="left: clamp(22px, {pct}%, calc(100% - 22px))"
		></div>
	{/if}
</div>
