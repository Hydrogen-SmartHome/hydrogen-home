<script lang="ts">
	import { get } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import type { Entity } from '$lib/types';

	let { visible }: { visible: Entity[] } = $props();
	type Point = [number, number];
	type History = { resolution: string; points: [number, unknown, unknown?, unknown?, unknown?][] };
	const day = 86400000;
	const sensors = $derived(visible.filter(e => e.area && e.kind === 'sensor' && e.device_class === 'temperature' && e.unit));
	const compatible = (a: Entity, b: Entity) => a.area !== b.area && a.unit === b.unit;
	const choices = $derived(sensors.filter(a => sensors.some(b => compatible(a, b))));
	let left = $state('');
	let right = $state('');
	const first = $derived(choices.find(e => e.id === left) ?? choices[0]);
	const others = $derived(choices.filter(e => compatible(first, e)));
	const second = $derived(others.find(e => e.id === right) ?? others[0]);
	const label = (e: Entity) => hub.areas.find(a => a.id === e.area)?.name + ' · ' + e.name;
	let series = $state<Point[][]>([]);
	let message = $state('');
	let end = $state(Date.now());
	const clock = (t: number) => new Date(t).toLocaleTimeString([], {hour:'2-digit', minute:'2-digit'});

	async function history(id: string, until: number) {
		const from = until - day;
		const data = await get<History>('/history/' + encodeURIComponent(id) + '?start=' + from + '&end=' + until);
		const points: Point[] = [];
		for (const row of data.points) {
			const v = data.resolution === 'raw' ? row[1] : row[1] ?? row[4];
			if (typeof v === 'number' && Number.isFinite(v)) points.push([Math.max(row[0], from), v]);
		}
		return points;
	}

	$effect(() => {
		if (!first || !second) return;
		const ids = [first.id, second.id];
		let cancelled = false;
		async function refresh() {
			const until = Date.now();
			try {
				const data = await Promise.all(ids.map(id => history(id, until)));
				if (cancelled) return;
				end = until;
				series = data;
				message = data.some(line => !line.length) ? 'Waiting for readings from both rooms.' : '';
			} catch { if (!cancelled) message = 'Could not load temperature history.'; }
		}
		message = 'Loading readings…';
		refresh();
		const timer = setInterval(refresh, 300000);
		return () => { cancelled = true; clearInterval(timer); };
	});

	const values = $derived(series.flatMap(line => line.map(p => p[1])));
	const low = $derived(Math.floor(Math.min(...values)) - 1);
	const high = $derived(Math.ceil(Math.max(...values)) + 1);
	function path(points: Point[]) {
		return points.map(([t,v], i) => {
			const x = 600 * (1 - (end - t) / day);
			const y = 150 * (high - v) / (high - low);
			return i ? 'H' + x + 'V' + y : 'M' + x + ' ' + y;
		}).join(' ') + ' H600';
	}
</script>

{#if first && second}
	<section class="mt-4 rounded-[24px] bg-surface p-5 shadow-card">
		<h2 class="section-title">Temperature · Last 24 hours</h2>
		<div class="my-4 grid gap-2 sm:grid-cols-2">
			{#each [first, second] as sensor, i}
				<label class="flex min-w-0 items-center gap-2 text-sm">
					<span class="size-3 shrink-0 rounded-full {i ? 'bg-orange-500' : 'bg-blue-500'}"></span>
					<select class="h-11 min-w-0 flex-1 truncate rounded-xl bg-surface-2 px-2" aria-label={'Temperature sensor ' + (i+1)}
						value={sensor.id} onchange={e => { if (i) right = e.currentTarget.value; else left = e.currentTarget.value; }}>
						{#each i ? others : choices as option}<option value={option.id}>{label(option)}</option>{/each}
					</select>
				</label>
			{/each}
		</div>
		{#if message}
			<p role="status" class="text-sm text-muted">{message}</p>
		{:else}
			<div class="flex gap-2 text-xs text-muted tabular">
				<div class="flex h-40 flex-col justify-between"><span>{high}{first.unit}</span><span>{low}{first.unit}</span></div>
				<div class="min-w-0 flex-1">
					<svg class="h-40 w-full" viewBox="0 0 600 150" preserveAspectRatio="none" role="img"
						aria-label={'Temperature history for ' + label(first) + ' and ' + label(second)}>
						{#each [1, 50, 100, 149] as y}<line x2="600" y1={y} y2={y} stroke="currentColor" opacity=".2" />{/each}
						{#each series as points, i}
							<path d={path(points)} fill="none" stroke={i ? '#f97316' : '#3b82f6'} stroke-width="2.5"
								stroke-dasharray={i ? '6 3' : undefined} vector-effect="non-scaling-stroke" />
						{/each}
					</svg>
					<div class="mt-2 flex justify-between"><span>{clock(end-day)}</span><span>{clock(end-day/2)}</span><span>Now</span></div>
				</div>
			</div>
		{/if}
	</section>
{/if}
