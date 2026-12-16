<script lang="ts">
	import { get } from '$lib/api';
	import { formatNumber } from '$lib/format';
	import type { Entity } from '$lib/types';

	let { entity }: { entity: Entity } = $props();

	const RANGES = [
		{ id: '24h', label: '24 h', ms: 864e5 },
		{ id: '7d', label: '7 days', ms: 7 * 864e5 },
		{ id: '30d', label: '30 days', ms: 30 * 864e5 }
	] as const;
	let range = $state<(typeof RANGES)[number]['id']>('24h');
	let points = $state<[number, any][]>([]);
	let loading = $state(true);
	let failed = $state(false);
	let hover = $state<number | null>(null);
	const W = 320;
	const H = 120;

	$effect(() => {
		const r = RANGES.find((x) => x.id === range)!;
		const end = Date.now();
		const start = end - r.ms;
		loading = true;
		failed = false;
		get<{ resolution: string; points: any[] }>(`/history/${encodeURIComponent(entity.id)}?start=${start}&end=${end}`)
			.then((res) => {
				// Bucketed rows are [ts, mean, min, max, last]; raw rows are [ts, value].
				points = res.points.map((p) => (res.resolution === 'raw' ? [p[0], p[1]] : [p[0], p[1] ?? p[4]]));
				// Extend the last value to now so the line reaches the right edge.
				if (points.length) points.push([end, points[points.length - 1][1]]);
				startTs = start;
				endTs = end;
			})
			.catch(() => (failed = true))
			.finally(() => (loading = false));
	});
	let startTs = $state(0);
	let endTs = $state(1);

	const numeric = $derived(points.length > 0 && points.every((p) => typeof p[1] === 'number' || p[1] === null));
	const nums = $derived(numeric ? points.map((p) => p[1] as number).filter((v) => v !== null) : []);
	const lo = $derived(nums.length ? Math.min(...nums) : 0);
	const hi = $derived(nums.length ? Math.max(...nums) : 1);
	const pad = $derived((hi - lo) * 0.15 || 1);
	const x = (t: number) => ((t - startTs) / (endTs - startTs)) * W;
	const y = (v: number) => H - ((v - (lo - pad)) / (hi + pad - (lo - pad))) * H;

	const valid = $derived(numeric ? (points.filter((p) => p[1] !== null) as [number, number][]) : []);
	const x0 = $derived(valid.length ? x(Math.max(valid[0][0], startTs)) : 0);
	// Step chart: a value holds until the next sample.
	const line = $derived(
		valid.length
			? `M ${x0.toFixed(1)} ${y(valid[0][1]).toFixed(1)}` +
					valid.slice(1).map(([t, v]) => ` H ${x(t).toFixed(1)} V ${y(v).toFixed(1)}`).join('')
			: ''
	);

	const bands = $derived.by(() => {
		if (numeric) return [];
		const out: { x: number; w: number; on: boolean; v: string }[] = [];
		for (let i = 0; i < points.length - 1; i++) {
			const [t, v] = points[i];
			const t2 = points[i + 1][0];
			out.push({ x: x(Math.max(t, startTs)), w: Math.max(0.5, x(t2) - x(Math.max(t, startTs))), on: ['on', 'open', 'unlocked', 'heat', 'playing'].includes(v), v: String(v) });
		}
		return out;
	});

	const hoverPoint = $derived.by(() => {
		if (hover === null || !points.length) return null;
		const t = startTs + (hover / W) * (endTs - startTs);
		let best = points[0];
		for (const p of points) if (p[0] <= t) best = p;
		return { t, v: best[1] };
	});
	const summary = $derived(
		numeric && nums.length
			? `Between ${formatNumber(lo, entity.unit)} and ${formatNumber(hi, entity.unit)} over the last ${RANGES.find((r) => r.id === range)!.label}`
			: 'History'
	);
</script>

<section aria-label="History" class="flex flex-col gap-2">
	<div class="flex items-center justify-between">
		<h3 class="text-sm font-medium text-muted">History</h3>
		<div class="flex gap-1" role="group" aria-label="Time range">
			{#each RANGES as r (r.id)}
				<button
					class="rounded-full px-2.5 py-1 text-xs font-medium {range === r.id ? 'bg-surface-2 text-ink' : 'text-muted'}"
					aria-pressed={range === r.id}
					onclick={() => (range = r.id)}>{r.label}</button
				>
			{/each}
		</div>
	</div>
	<div class="relative h-32 rounded-2xl bg-surface-2/60 p-2">
		{#if loading && !points.length}
			<div class="h-full animate-pulse rounded-xl bg-surface-2"></div>
		{:else if failed}
			<p class="grid h-full place-items-center text-sm text-muted">Couldn't load history</p>
		{:else if !points.length}
			<p class="grid h-full place-items-center text-sm text-muted">No history yet</p>
		{:else}
			<svg
				viewBox="0 0 {W} {H}"
				preserveAspectRatio="none"
				class="h-full w-full overflow-visible"
				role="img"
				aria-label={summary}
				onpointermove={(e) => {
					const r = (e.currentTarget as SVGElement).getBoundingClientRect();
					hover = ((e.clientX - r.left) / r.width) * W;
				}}
				onpointerleave={() => (hover = null)}
			>
				<defs>
					<linearGradient id="h2-fill" x1="0" x2="0" y1="0" y2="1">
						<stop offset="0" stop-color="var(--accent)" stop-opacity="0.22" />
						<stop offset="1" stop-color="var(--accent)" stop-opacity="0" />
					</linearGradient>
				</defs>
				{#if numeric}
					<path d="{line} V {H} H {x0} Z" fill="url(#h2-fill)" stroke="none" />
					<path d={line} fill="none" stroke="var(--accent)" stroke-width="2" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
				{:else}
					{#each bands as b, i (i)}
						<rect x={b.x} y={H * 0.3} width={b.w} height={H * 0.4} rx="3" fill={b.on ? 'var(--warm)' : 'var(--surface-3)'} />
					{/each}
				{/if}
				{#if hover !== null}
					<line x1={hover} x2={hover} y1="0" y2={H} stroke="var(--muted)" stroke-width="1" vector-effect="non-scaling-stroke" opacity="0.5" />
				{/if}
			</svg>
			{#if numeric}
				<span class="absolute top-2 right-3 text-[11px] text-muted tabular">{formatNumber(hi, entity.unit)}</span>
				<span class="absolute right-3 bottom-2 text-[11px] text-muted tabular">{formatNumber(lo, entity.unit)}</span>
			{/if}
			{#if hoverPoint}
				<div class="pointer-events-none absolute top-2 left-3 rounded-lg bg-surface px-2 py-1 text-xs shadow-card tabular">
					{typeof hoverPoint.v === 'number' ? formatNumber(hoverPoint.v, entity.unit) : hoverPoint.v}
					<span class="text-muted">· {new Date(hoverPoint.t).toLocaleString(undefined, { hour: '2-digit', minute: '2-digit', day: range === '24h' ? undefined : 'numeric', month: range === '24h' ? undefined : 'short' })}</span>
				</div>
			{/if}
		{/if}
	</div>
</section>
