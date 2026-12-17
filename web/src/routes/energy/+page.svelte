<script lang="ts">
	import SigenHouse from "$lib/components/SigenHouse.svelte";
	import { onMount } from 'svelte';
	import { get, put, ApiError } from '$lib/api';
	import { hub } from '$lib/hub.svelte';
	import { toast } from '$lib/toast.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Sheet from '$lib/components/Sheet.svelte';

	type Period = 'day' | 'week' | 'month' | 'year';
	interface Report {
		period: Period;
		date: string;
		edges: number[];
		now: number;
		configured: boolean;
		series: Record<string, number[]>;
		totals: Record<string, number | null>;
		price: number | null;
		export_price: number | null;
		currency: string;
		devices: { entity_id: string; name: string; kwh: number; cost: number | null; series: number[] }[];
	}
	interface Config {
		grid_import: string[];
		grid_export: string[];
		solar: string[];
		battery_charge: string[];
		battery_discharge: string[];
		devices: string[];
		price: number | null;
		export_price: number | null;
		currency: string | null;
	}
	type Role = 'grid_import' | 'grid_export' | 'solar' | 'battery_charge' | 'battery_discharge' | 'devices';
	const ROLES: { key: Role; label: string; hint: string }[] = [
		{ key: 'grid_import', label: 'Bought from the grid', hint: 'Your main electricity meter' },
		{ key: 'grid_export', label: 'Sold to the grid', hint: 'Feed-in meter, if you have solar' },
		{ key: 'solar', label: 'Solar production', hint: 'Inverter or production meter' },
		{ key: 'battery_charge', label: 'Into the battery', hint: '' },
		{ key: 'battery_discharge', label: 'Out of the battery', hint: '' },
		{ key: 'devices', label: 'Individual devices', hint: 'Plugs and appliances with their own meter' }
	];

	let period = $state<Period>('day');
	let date = $state(today());
	let report = $state<Report | null>(null);
	let error = $state('');
	let configOpen = $state(false);
	let cfg = $state<Config | null>(null);
	let meters = $state<{ entity_id: string; name: string; unit: string }[]>([]);
	let saving = $state(false);
	const admin = $derived(hub.user?.is_admin ?? false);

	function today() {
		const d = new Date();
		return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
	}
	function shift(dir: number) {
		const d = new Date(date + 'T12:00:00');
		if (period === 'day') d.setDate(d.getDate() + dir);
		else if (period === 'week') d.setDate(d.getDate() + 7 * dir);
		else if (period === 'month') d.setMonth(d.getMonth() + dir, 1);
		else d.setFullYear(d.getFullYear() + dir, 0, 1);
		date = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
	}

	async function load() {
		try {
			report = await get<Report>(`/energy?period=${period}&date=${date}`);
			error = '';
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Couldn’t load energy data';
		}
	}
	$effect(() => {
		period;
		date;
		load();
	});
	onMount(() => {
		const t = setInterval(() => date === today() && load(), 60_000);
		return () => clearInterval(t);
	});

	async function openConfig() {
		[cfg, meters] = await Promise.all([get<Config>('/energy/config'), get('/energy/meters')]);
		configOpen = true;
	}
	function toggleMeter(role: Role, id: string) {
		if (!cfg) return;
		const list = cfg[role];
		cfg[role] = list.includes(id) ? list.filter((x) => x !== id) : [...list, id];
	}
	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!cfg) return;
		saving = true;
		try {
			const body = $state.snapshot(cfg);
			for (const k of ['price', 'export_price'] as const) if ((body[k] as unknown) === '' || body[k] === undefined) body[k] = null;
			await put('/energy/config', body);
			configOpen = false;
			toast('Energy settings saved');
			load();
		} catch (err) {
			toast(err instanceof ApiError ? err.message : 'Couldn’t save', 'error');
		} finally {
			saving = false;
		}
	}

	const kwh = (v: number | null | undefined) => (v == null ? '–' : v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2));
	const money = (v: number | null | undefined, cur: string) =>
		v == null ? '–' : new Intl.NumberFormat(undefined, { style: 'currency', currency: cur || 'EUR' }).format(v);

	const title = $derived.by(() => {
		const d = new Date(date + 'T12:00:00');
		if (period === 'day') return date === today() ? 'Today' : d.toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' });
		if (period === 'week') {
			const m = new Date(d);
			m.setDate(d.getDate() - ((d.getDay() + 6) % 7));
			return `Week of ${m.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}`;
		}
		if (period === 'month') return d.toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
		return String(d.getFullYear());
	});

	function label(ts: number) {
		const d = new Date(ts);
		if (period === 'day') return String(d.getHours());
		if (period === 'week') return d.toLocaleDateString(undefined, { weekday: 'narrow' });
		if (period === 'month') return String(d.getDate());
		return d.toLocaleDateString(undefined, { month: 'narrow' });
	}

	// Stacked bars: where the home's energy came from, and what was sold, per bucket.
	const chart = $derived.by(() => {
		if (!report) return null;
		const s = report.series;
		const n = report.edges.length - 1;
		const bars = Array.from({ length: n }, (_, i) => {
			const solarUsed = Math.max(0, (s.solar[i] ?? 0) - (s.grid_export[i] ?? 0));
			return {
				ts: report!.edges[i],
				grid: s.grid_import[i] ?? 0,
				solar: Math.min(solarUsed, s.consumption[i] ?? 0),
				battery: s.battery_discharge[i] ?? 0,
				exported: s.grid_export[i] ?? 0,
				future: report!.edges[i] > report!.now
			};
		});
		const max = Math.max(0.001, ...bars.map((b) => Math.max(b.grid + b.solar + b.battery, b.exported)));
		return { bars, max, exports: bars.some((b) => b.exported > 0) };
	});
	const H = 180;
</script>

<svelte:head><title>Energy · Hydrogen</title></svelte:head>

<div class="mb-5 flex items-center gap-3 pt-2">
	<h1 class="mr-auto large-title">Energy</h1>
	{#if admin}
		<button class="flex h-10 items-center gap-1.5 rounded-full bg-surface-2 px-4 text-sm font-medium" onclick={openConfig}><Icon name="settings" size={16} />Meters</button>
	{/if}
</div>

{#if hub.config?.sigenergy}<SigenHouse />{/if}
<div class="mb-5 flex flex-wrap items-center gap-3">
	<div class="flex rounded-full bg-surface-2 p-0.5" role="group" aria-label="Period">
		{#each [['day', 'Day'], ['week', 'Week'], ['month', 'Month'], ['year', 'Year']] as const as [p, l] (p)}
			<button
				class="h-8 rounded-full px-3.5 text-[13px] font-medium {period === p ? 'bg-segment text-ink shadow-[0_1px_3px_rgb(0_0_0/0.12)]' : 'text-muted'}"
				aria-pressed={period === p}
				onclick={() => (period = p)}>{l}</button
			>
		{/each}
	</div>
	<div class="ml-auto flex items-center gap-1">
		<button class="grid size-9 place-items-center rounded-full hover:bg-surface-2" aria-label="Previous" onclick={() => shift(-1)}><Icon name="chevron-left" size={18} /></button>
		<span class="min-w-36 text-center font-medium" aria-live="polite">{title}</span>
		<button class="grid size-9 place-items-center rounded-full hover:bg-surface-2" aria-label="Next" onclick={() => shift(1)}><Icon name="chevron-right" size={18} /></button>
	</div>
</div>

{#if error}
	<p class="rounded-2xl bg-alert-soft p-4 text-sm text-alert">{error}</p>
{:else if report && !report.configured}
	<div class="rounded-[28px] bg-surface p-8 text-center shadow-card">
		<Icon name="zap" size={32} class="mx-auto text-warm" />
		<h2 class="mt-3 text-lg font-semibold">Track your electricity</h2>
		<p class="mx-auto mt-1 max-w-md text-sm text-muted">
			Pick the meters Hydrogen should read: your main meter, solar and any plugs that measure energy. Usage is worked out from their readings, including meter resets.
		</p>
		{#if admin}<button class="mt-5 h-11 rounded-full bg-accent px-5 font-medium text-accent-ink" onclick={openConfig}>Choose meters</button>{/if}
	</div>
{:else if report}
	{@const t = report.totals}
	<div class="grid grid-cols-2 gap-3 md:grid-cols-4">
		<div class="rounded-[22px] bg-surface p-4 shadow-card">
			<div class="text-sm text-muted">Used</div>
			<div class="mt-1 text-2xl font-semibold tabular">{kwh(t.consumption)} <span class="text-base font-normal text-muted">kWh</span></div>
		</div>
		<div class="rounded-[22px] bg-surface p-4 shadow-card">
			<div class="text-sm text-muted">From the grid</div>
			<div class="mt-1 text-2xl font-semibold tabular">{kwh(t.grid_import)} <span class="text-base font-normal text-muted">kWh</span></div>
		</div>
		{#if (t.solar ?? 0) > 0 || report.series.solar.some((v) => v > 0)}
			<div class="rounded-[22px] bg-surface p-4 shadow-card">
				<div class="text-sm text-muted">Solar</div>
				<div class="mt-1 text-2xl font-semibold tabular">{kwh(t.solar)} <span class="text-base font-normal text-muted">kWh</span></div>
				{#if t.self_sufficiency != null}<div class="mt-0.5 text-xs text-muted">{Math.round((t.self_sufficiency ?? 0) * 100)}% self-sufficient</div>{/if}
			</div>
		{/if}
		{#if (t.grid_export ?? 0) > 0}
			<div class="rounded-[22px] bg-surface p-4 shadow-card">
				<div class="text-sm text-muted">Sold</div>
				<div class="mt-1 text-2xl font-semibold tabular">{kwh(t.grid_export)} <span class="text-base font-normal text-muted">kWh</span></div>
			</div>
		{/if}
		<div class="rounded-[22px] bg-surface p-4 shadow-card">
			<div class="text-sm text-muted">Cost</div>
			<div class="mt-1 text-2xl font-semibold tabular">{t.cost == null ? '–' : money(t.cost, report.currency)}</div>
			{#if t.cost == null && admin}<button class="mt-0.5 text-xs text-accent" onclick={openConfig}>Add your price</button>{/if}
		</div>
	</div>

	{#if chart}
		<section class="mt-4 rounded-[28px] bg-surface p-5 shadow-card" aria-label="Usage chart">
			<div class="mb-3 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
				<span class="flex items-center gap-1.5"><span class="size-2.5 rounded-sm bg-accent"></span>Grid</span>
				<span class="flex items-center gap-1.5"><span class="size-2.5 rounded-sm bg-warm"></span>Solar</span>
				{#if report.series.battery_discharge.some((v) => v > 0)}<span class="flex items-center gap-1.5"><span class="size-2.5 rounded-sm bg-ok"></span>Battery</span>{/if}
				{#if chart.exports}<span class="flex items-center gap-1.5"><span class="size-2.5 rounded-sm bg-cool"></span>Sold</span>{/if}
			</div>
			<svg viewBox="0 0 {chart.bars.length * 10} {H + 16}" class="h-56 w-full" preserveAspectRatio="none" role="img" aria-label="Energy use per {period === 'day' ? 'hour' : period === 'year' ? 'month' : 'day'}">
				{#each chart.bars as b, i (b.ts)}
					{@const sc = (v: number) => (v / chart.max) * H * (chart.exports ? 0.7 : 1)}
					{@const base = chart.exports ? H * 0.7 : H}
					<g class={b.future ? 'opacity-30' : ''}>
						<title>{label(b.ts)}: {kwh(b.grid + b.solar + b.battery)} kWh used{b.exported ? `, ${kwh(b.exported)} kWh sold` : ''}</title>
						<rect x={i * 10 + 1.5} width="7" y={base - sc(b.grid)} height={sc(b.grid)} class="fill-accent" />
						<rect x={i * 10 + 1.5} width="7" y={base - sc(b.grid + b.solar)} height={sc(b.solar)} class="fill-warm" />
						<rect x={i * 10 + 1.5} width="7" y={base - sc(b.grid + b.solar + b.battery)} height={sc(b.battery)} class="fill-ok" />
						{#if b.exported}<rect x={i * 10 + 1.5} width="7" y={base} height={sc(b.exported) * 0.43} class="fill-cool" />{/if}
					</g>
				{/each}
				<line x1="0" x2={chart.bars.length * 10} y1={chart.exports ? H * 0.7 : H} y2={chart.exports ? H * 0.7 : H} class="stroke-line" stroke-width="0.5" />
			</svg>
			<div class="mt-1 flex text-[10px] text-faint tabular" aria-hidden="true">
				{#each chart.bars as b, i (b.ts)}
					<span class="flex-1 text-center">{chart.bars.length <= 12 || i % Math.ceil(chart.bars.length / 12) === 0 ? label(b.ts) : ''}</span>
				{/each}
			</div>
		</section>
	{/if}

	<section class="mt-6" aria-labelledby="dev-h">
		<h2 id="dev-h" class="section-title mb-3">By device</h2>
		{#if report.devices.length}
			{@const top = Math.max(0.001, ...report.devices.map((d) => d.kwh), t.untracked ?? 0)}
			<ul class="flex flex-col gap-2 rounded-[22px] bg-surface p-4 shadow-card">
				{#each [...report.devices, ...((t.untracked ?? 0) > 0 && (t.consumption ?? 0) > 0 ? [{ entity_id: '', name: 'Everything else', kwh: t.untracked ?? 0, cost: report.price != null ? (t.untracked ?? 0) * report.price : null, series: [] }] : [])] as d (d.entity_id || 'rest')}
					<li class="grid grid-cols-[1fr_auto] items-center gap-x-3 gap-y-1">
						<span class="truncate font-medium {d.entity_id ? '' : 'text-muted'}">{d.name}</span>
						<span class="text-sm tabular">{kwh(d.kwh)} kWh{d.cost != null ? ` · ${money(d.cost, report.currency)}` : ''}</span>
						<span class="col-span-2 h-1.5 overflow-hidden rounded-full bg-surface-2"><span class="block h-full rounded-full {d.entity_id ? 'bg-accent' : 'bg-surface-3'}" style="width: {(d.kwh / top) * 100}%"></span></span>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="text-sm text-muted">Add plugs or appliances with an energy meter to see what uses the most.</p>
		{/if}
	</section>
{/if}

{#if cfg}
	<Sheet bind:open={configOpen} title="Energy meters" wide>
		<form class="flex flex-col gap-5 px-5" onsubmit={save}>
			{#if !meters.length}
				<p class="text-sm text-muted">No energy meters yet. Hydrogen lists sensors measured in kWh, Wh or MWh.</p>
			{/if}
			{#each ROLES as r (r.key)}
				<fieldset>
					<legend class="font-medium">{r.label}</legend>
					{#if r.hint}<p class="text-xs text-muted">{r.hint}</p>{/if}
					<div class="mt-2 flex flex-wrap gap-2">
						{#each meters as m (m.entity_id)}
							{@const on = cfg[r.key].includes(m.entity_id)}
							<button type="button" aria-pressed={on} class="h-9 rounded-full px-3 text-sm {on ? 'bg-ink text-bg' : 'bg-surface-2 text-muted'}" onclick={() => toggleMeter(r.key, m.entity_id)}>
								{m.name} <span class="opacity-60">{m.unit}</span>
							</button>
						{/each}
					</div>
				</fieldset>
			{/each}
			<div class="grid grid-cols-3 gap-3">
				<label class="text-sm font-medium">Price per kWh<input type="number" step="0.0001" min="0" bind:value={cfg.price} class="mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3 tabular" /></label>
				<label class="text-sm font-medium">Paid per kWh sold<input type="number" step="0.0001" min="0" bind:value={cfg.export_price} class="mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3 tabular" /></label>
				<label class="text-sm font-medium">Currency<input maxlength="3" bind:value={cfg.currency} placeholder="EUR" class="mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3 uppercase" /></label>
			</div>
			<button disabled={saving} class="h-12 rounded-2xl bg-accent font-semibold text-accent-ink">{saving ? 'Saving…' : 'Save'}</button>
		</form>
	</Sheet>
{/if}
