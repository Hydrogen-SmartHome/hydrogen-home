<script lang="ts">
	import { get } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import type { Entity } from '$lib/types';

	let { visible }: { visible: Entity[] } = $props();
	type Point = [number, number | null];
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
	let message = $state('Loading readings…');
	let end = $state(Date.now());
	const clock = (t: number) => new Date(t).toLocaleTimeString([], {hour:'2-digit', minute:'2-digit'});

	async function history(id: string, until: number) {
		const from = until - day;
		const data = await get<History>('/history/' + encodeURIComponent(id) + '?start=' + from + '&end=' + until);
		const points: Point[] = [];
		for (const row of data.points) {
			const v = data.resolution === 'raw' ? row[1] : row[1] ?? row[4];
			points.push([Math.max(row[0], from), typeof v === 'number' && Number.isFinite(v) ? v : null]);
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
				message = data.some(line => !line.some(([, v]) => v !== null)) ? 'Waiting for readings from both rooms.' : '';
			} catch { if (!cancelled) message = 'Could not load temperature history.'; }
		}
		message = 'Loading readings…';
		refresh();
		const timer = setInterval(refresh, 300000);
		return () => { cancelled = true; clearInterval(timer); };
	});

	let minutesAgo = $state(0);
	const selected = $derived(end - minutesAgo * 60000);
	const bounds = $derived.by(() => {
		let low = Infinity;
		let high = -Infinity;
		for (const line of series) {
			for (const [, value] of line) {
				if (value === null) continue;
				low = Math.min(low, value);
				high = Math.max(high, value);
			}
		}
		return { low: Math.floor(low) - 1, high: Math.ceil(high) + 1 };
	});

	function reading(points: Point[], time: number) {
		let left = 0;
		let right = points.length;
		while (left < right) {
			const mid = Math.floor((left + right) / 2);
			if (points[mid][0] <= time) left = mid + 1;
			else right = mid;
		}
		return points[left - 1]?.[1] ?? null;
	}

	const x = (t: number) => 600 * (1 - (end - t) / day);
	function path(points: Point[]) {
		const { high, low } = bounds;
		const commands: string[] = [];
		let drawing = false;
		for (const [t, value] of points) {
			// Hold a reading until the next sample, including an explicit outage.
			if (drawing) commands.push('H' + x(t));
			if (value !== null) {
				const y = 150 * (high - value) / (high - low);
				commands.push(drawing ? 'V' + y : 'M' + x(t) + ' ' + y);
			}
			drawing = value !== null;
		}
		if (drawing) commands.push('H600');
		return commands.join(' ');
	}
	const paths = $derived(series.map(path));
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
				<div class="flex h-40 flex-col justify-between"><span>{bounds.high}{first.unit}</span><span>{bounds.low}{first.unit}</span></div>
				<div class="min-w-0 flex-1">
					<svg class="h-40 w-full" viewBox="0 0 600 150" preserveAspectRatio="none" role="img"
						aria-label={'Temperature history for ' + label(first) + ' and ' + label(second)}>
						{#each [1, 50, 100, 149] as y}<line x2="600" y1={y} y2={y} stroke="currentColor" opacity=".2" />{/each}
						{#each paths as d, i}
							<path {d} fill="none" stroke={i ? '#f97316' : '#3b82f6'} stroke-width="2.5"
								stroke-dasharray={i ? '6 3' : undefined} vector-effect="non-scaling-stroke" />
						{/each}
						<line x1={x(selected)} x2={x(selected)} y2="150" stroke="currentColor" stroke-dasharray="3 3" />
					</svg>
					<input type="range" min="0" max="1440" step="1" value={1440 - minutesAgo}
						aria-label="Compare temperatures at time" aria-valuetext={new Date(selected).toLocaleString()}
						class="block h-8 w-full cursor-pointer accent-accent"
						oninput={event => minutesAgo = 1440 - event.currentTarget.valueAsNumber} />
					<div class="mt-2 flex justify-between"><span>{clock(end-day)}</span><span>{clock(end-day/2)}</span><span>Now</span></div>
				</div>
			</div>
			<div class="mt-4 flex flex-wrap items-center gap-x-5 gap-y-2 text-sm tabular">
				<time class="font-semibold">{minutesAgo ? new Date(selected).toLocaleString([], {weekday: 'short', hour: '2-digit', minute: '2-digit'}) : 'Now'}</time>
				{#each [first, second] as sensor, i}
					{@const value = reading(series[i], selected)}
					<span class="flex items-center gap-2">
						<span class="size-2.5 rounded-full {i ? 'bg-orange-500' : 'bg-blue-500'}"></span>
						{hub.areas.find(a => a.id === sensor.area)?.name}
						<strong>{value === null ? 'No reading' : value.toFixed(1) + sensor.unit}</strong>
					</span>
				{/each}
			</div>
		{/if}
	</section>
{/if}
