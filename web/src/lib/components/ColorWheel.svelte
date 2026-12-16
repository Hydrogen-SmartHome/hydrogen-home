<script lang="ts">
	// Hue around the circle, saturation from the centre out.
	let {
		hs,
		onchange
	}: { hs: [number, number]; onchange: (hs: [number, number]) => void } = $props();

	let el: HTMLDivElement;
	let dragging = false;
	let local = $state<[number, number] | null>(null);
	const shown = $derived(local ?? hs);
	const knob = $derived.by(() => {
		const a = ((shown[0] - 90) * Math.PI) / 180;
		const r = (shown[1] / 100) * 50;
		return { x: 50 + r * Math.cos(a), y: 50 + r * Math.sin(a) };
	});

	function pick(e: PointerEvent): [number, number] {
		const r = el.getBoundingClientRect();
		const dx = e.clientX - (r.left + r.width / 2);
		const dy = e.clientY - (r.top + r.height / 2);
		const h = (Math.atan2(dy, dx) * 180) / Math.PI + 90;
		const s = Math.min(100, (Math.hypot(dx, dy) / (r.width / 2)) * 100);
		return [Math.round((h + 360) % 360), Math.round(s)];
	}

	function key(e: KeyboardEvent) {
		const [h, s] = shown;
		const m: Record<string, [number, number]> = {
			ArrowLeft: [(h + 355) % 360, s],
			ArrowRight: [(h + 5) % 360, s],
			ArrowUp: [h, Math.min(100, s + 5)],
			ArrowDown: [h, Math.max(0, s - 5)]
		};
		if (!(e.key in m)) return;
		e.preventDefault();
		local = m[e.key];
		onchange(m[e.key]);
		setTimeout(() => (local = null), 1200);
	}
</script>

<div
	bind:this={el}
	role="slider"
	tabindex="0"
	aria-label="Colour"
	aria-valuemin={0}
	aria-valuemax={359}
	aria-valuenow={shown[0]}
	aria-valuetext="hue {shown[0]} degrees, saturation {shown[1]} percent"
	class="relative aspect-square w-full max-w-64 touch-none rounded-full select-none"
	style="background: radial-gradient(circle closest-side, #fff, transparent), conic-gradient(red, yellow, lime, cyan, blue, magenta, red)"
	onpointerdown={(e) => {
		el.setPointerCapture(e.pointerId);
		dragging = true;
		local = pick(e);
	}}
	onpointermove={(e) => dragging && (local = pick(e))}
	onpointerup={() => {
		dragging = false;
		if (local) onchange(local);
		setTimeout(() => (local = null), 1200);
	}}
	onkeydown={key}
>
	<div
		class="pointer-events-none absolute size-8 -translate-1/2 rounded-full border-[3px] border-white shadow-[0_1px_6px_rgb(0_0_0/0.35)]"
		style="left: {knob.x}%; top: {knob.y}%; background: hsl({shown[0]} {shown[1]}% {100 - shown[1] / 2}%)"
	></div>
</div>
