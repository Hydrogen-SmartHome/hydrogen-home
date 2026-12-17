<script lang="ts">
	// Edits one trigger, condition or action in place. Only the keys a field owns are
	// touched, so anything else on the item survives.
	import { hub } from '$lib/hub.svelte';
	import { statesFor, stateOptionLabel, type Item } from '$lib/automation';
	import type { Kind } from '$lib/types';
	import EntityPicker from './EntityPicker.svelte';

	let { item = $bindable(), section, scenes }: { item: Item; section: 'trigger' | 'condition' | 'action'; scenes: { id: string; name: string }[] } = $props();
	const uid = Math.random().toString(36).slice(2, 8);
	const field = 'mt-1.5 h-11 w-full rounded-xl bg-surface-2 px-3';
	const timer = (id:string)=>hub.entities[id]?.capabilities?.type==='timer';
	const choices = (id:string)=>timer(id)?['running','paused','finished','canceled']:statesFor(kindOf(id));
	const kindOf = (id?: string): Kind | undefined => (id ? hub.entities[id]?.kind : undefined);

	// Helpers for optional numeric fields expressed in minutes.
	function mins(key: string) {
		return {
			get v() {
				return item[key] ? item[key] / 60 : '';
			},
			set v(m: number | string) {
				if (m === '' || m === null || Number(m) <= 0) delete item[key];
				else item[key] = Math.round(Number(m) * 60);
			}
		};
	}
	function opt(key: string, obj: Record<string, any> = item) {
		return {
			get v() {
				return obj[key] ?? '';
			},
			set v(x: any) {
				if (x === '' || x === null || x === undefined) delete obj[key];
				else obj[key] = typeof x === 'string' && x.trim() !== '' && !isNaN(Number(x)) && key !== 'at' ? Number(x) : x;
			}
		};
	}
	const forMin = mins('for_s');
	const timeoutMin = mins('timeout_s');
	const above = opt('above');
	const below = opt('below');

	const WEEKDAYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'];
	function toggleDay(d: string) {
		const cur: string[] = item.weekdays ?? [];
		const next = cur.includes(d) ? cur.filter((x) => x !== d) : [...cur, d];
		if (next.length) item.weekdays = next;
		else delete item.weekdays;
	}

	// Service calls: the entity decides the domain.
	const callEntity = $derived(item.type === 'call' ? [item.target?.entity_id].flat()[0] ?? '' : '');
	const callKind = $derived(kindOf(callEntity));
	const SERVICES: Record<string, string[]> = {
		light: ['turn_on', 'turn_off', 'toggle'],
		switch: ['turn_on', 'turn_off', 'toggle'],
		cover: ['open', 'close', 'stop', 'set_position'],
		lock: ['lock', 'unlock'],
		climate: ['set_temperature', 'set_mode', 'turn_on', 'turn_off'],
		media_player: ['play', 'pause', 'turn_on', 'turn_off', 'set_volume']
	};
	const services = $derived(callKind ? (SERVICES[callKind] ?? []) : []);
	function setCallEntity(id: string) {
		item.target = { ...(item.target ?? {}), entity_id: id };
		const k = kindOf(id);
		if (k && item.domain !== k) {
			item.domain = k;
			item.service = SERVICES[k]?.[0] ?? 'turn_on';
			item.data = {};
		}
	}
	if (item.type === 'call' && !item.data) item.data = {};
	const bri = $derived(item.type === 'call' ? opt('brightness_pct', item.data ?? {}) : opt('x'));
</script>

<div class="flex flex-col gap-4">
	{#if item.type === 'state' && section === 'trigger'}
		<EntityPicker id="e-{uid}" label="Device" bind:value={item.entity_id} onchange={e=>{
			delete item.to;delete item.above;delete item.below;
			if(e && timer(e.id))item.to='finished';
			else if(e && e.kind!=='sensor')item.to='on';
		}} />
		{@const kind = kindOf(item.entity_id)}
		{#if kind === 'sensor' && !timer(item.entity_id)}
			<div class="grid grid-cols-2 gap-3">
				<label class="text-sm font-medium">Goes above<input type="number" step="any" bind:value={above.v} class={field} /></label>
				<label class="text-sm font-medium">or below<input type="number" step="any" bind:value={below.v} class={field} /></label>
			</div>
		{:else}
			<label class="text-sm font-medium"
				>Becomes
				<select class={field} value={item.to ?? ''} onchange={(e) => { const v = e.currentTarget.value; if (v) item.to = v; else delete item.to; }}>
					<option value="">Any change</option>
					{#each choices(item.entity_id) as s (s)}<option value={s}>{stateOptionLabel(item.entity_id, s)}</option>{/each}
				</select>
			</label>
		{/if}
		<label class="text-sm font-medium">And stays that way for (minutes, optional)<input type="number" min="0" step="any" bind:value={forMin.v} class={field} /></label>
	{:else if item.type === 'time' && section === 'trigger'}
		<label class="text-sm font-medium">Time<input type="time" bind:value={item.at} class={field} /></label>
	{:else if item.type === 'sun' && section === 'trigger'}
		<div class="grid grid-cols-2 gap-3">
			<label class="text-sm font-medium">At<select bind:value={item.event} class={field}><option value="sunrise">Sunrise</option><option value="sunset">Sunset</option></select></label>
			<label class="text-sm font-medium">Offset (minutes, − is before)<input type="number" bind:value={item.offset_min} class={field} /></label>
		</div>
	{:else if item.type === 'cron'}
		<label class="text-sm font-medium">Cron expression (with seconds)<input bind:value={item.expr} class="{field} font-mono" spellcheck="false" /></label>
		<p class="text-xs text-muted">sec min hour day month weekday, e.g. <code>0 */15 * * * *</code> every 15 minutes.</p>
	{:else if item.type === 'webhook'}
		<label class="text-sm font-medium">Webhook id<input bind:value={item.id} class="{field} font-mono" spellcheck="false" /></label>
		<p class="text-xs break-all text-muted">POST to <code>{location.origin}/api/webhook/{item.id}</code>. Anyone with this URL can run the automation; keep it secret.</p>
	{:else if item.type === 'event'}
		<EntityPicker id="e-{uid}" label="Device" bind:value={item.entity_id} />
		<label class="text-sm font-medium">Event (empty for any)<input value={item.event ?? ''} oninput={(e) => { const v = e.currentTarget.value.trim(); if (v) item.event = v; else delete item.event; }} class={field} /></label>
	{:else if item.type === 'state' || item.type === 'numeric'}
		<EntityPicker id="e-{uid}" label="Device" bind:value={item.entity_id} />
		{#if item.type === 'numeric'}
			<div class="grid grid-cols-2 gap-3">
				<label class="text-sm font-medium">Above<input type="number" step="any" bind:value={above.v} class={field} /></label>
				<label class="text-sm font-medium">Below<input type="number" step="any" bind:value={below.v} class={field} /></label>
			</div>
		{:else}
			<label class="text-sm font-medium"
				>Is
				<select class={field} value={[item.state].flat()[0] ?? ''} onchange={(e) => (item.state = e.currentTarget.value)}>
					{#each choices(item.entity_id) as s (s)}<option value={s}>{stateOptionLabel(item.entity_id, s)}</option>{/each}
				</select>
			</label>
		{/if}
	{:else if item.type === 'time'}
		<div class="grid grid-cols-2 gap-3">
			<label class="text-sm font-medium">After<input type="time" value={item.after ?? ''} oninput={(e) => { const v = e.currentTarget.value; if (v) item.after = v; else delete item.after; }} class={field} /></label>
			<label class="text-sm font-medium">Before<input type="time" value={item.before ?? ''} oninput={(e) => { const v = e.currentTarget.value; if (v) item.before = v; else delete item.before; }} class={field} /></label>
		</div>
	{:else if item.type === 'sun'}
		<label class="text-sm font-medium"
			>When
			<select
				class={field}
				value={`${item.after ?? ''}-${item.before ?? ''}`}
				onchange={(e) => {
					const [a, b] = e.currentTarget.value.split('-');
					if (a) item.after = a; else delete item.after;
					if (b) item.before = b; else delete item.before;
				}}
			>
				<option value="sunset-sunrise">It’s dark</option>
				<option value="sunrise-sunset">It’s light</option>
				<option value="sunset-">After sunset</option>
				<option value="-sunrise">Before sunrise</option>
			</select>
		</label>
	{:else if item.type === 'presence'}
		<label class="text-sm font-medium"
			>Who
			<select class={field} value={item.present === false ? 'no' : 'yes'} onchange={(e) => (item.present = e.currentTarget.value === 'yes')}>
				<option value="yes">Someone is home</option>
				<option value="no">Nobody is home</option>
			</select>
		</label>
		<p class="text-xs text-muted">Uses presence and occupancy sensors.</p>
	{:else if item.type === 'call'}
		<EntityPicker id="e-{uid}" label="Device" value={callEntity} kinds={['light', 'switch', 'cover', 'lock', 'climate', 'media_player']} onchange={(e) => e && setCallEntity(e.id)} />
		{#if services.length}
			<label class="text-sm font-medium"
				>Do
				<select bind:value={item.service} class={field}>
					{#each services as s (s)}<option value={s}>{s.replace('_', ' ')}</option>{/each}
				</select>
			</label>
		{/if}
		{#if item.domain === 'light' && item.service === 'turn_on'}
			<label class="text-sm font-medium">Brightness % (optional)<input type="number" min="1" max="100" bind:value={bri.v} class={field} /></label>
		{:else if item.service === 'set_position'}
			<label class="text-sm font-medium">Position %<input type="number" min="0" max="100" bind:value={item.data.position} class={field} /></label>
		{:else if item.service === 'set_temperature'}
			<label class="text-sm font-medium">Temperature °<input type="number" step="0.5" bind:value={item.data.temperature} class={field} /></label>
		{:else if item.service === 'set_mode'}
			<label class="text-sm font-medium">Mode<select bind:value={item.data.mode} class={field}>{#each statesFor('climate') as m (m)}<option value={m}>{m}</option>{/each}</select></label>
		{/if}
	{:else if item.type === 'delay'}
		<label class="text-sm font-medium">Minutes<input type="number" min="0" step="any" value={item.seconds / 60} oninput={(e) => (item.seconds = Math.max(0, Number(e.currentTarget.value) * 60))} class={field} /></label>
	{:else if item.type === 'wait'}
		<EntityPicker id="e-{uid}" label="Until" bind:value={item.entity_id} />
		<label class="text-sm font-medium"
			>Is
			<select class={field} value={[item.state].flat()[0] ?? ''} onchange={(e) => (item.state = e.currentTarget.value)}>
				{#each choices(item.entity_id) as s (s)}<option value={s}>{stateOptionLabel(item.entity_id, s)}</option>{/each}
			</select>
		</label>
		<div class="grid grid-cols-2 gap-3">
			<label class="text-sm font-medium">For (minutes)<input type="number" min="0" step="any" bind:value={forMin.v} class={field} /></label>
			<label class="text-sm font-medium">Give up after (min)<input type="number" min="0" step="any" bind:value={timeoutMin.v} class={field} /></label>
		</div>
	{:else if item.type === 'shopping'}
		<label>Shopping item<input bind:value={item.name} class={field} required maxlength="100"/></label>
	{:else if item.type === 'notify'}
		<label class="text-sm font-medium">Title (optional)<input value={item.title ?? ''} oninput={(e) => { const v = e.currentTarget.value; if (v) item.title = v; else delete item.title; }} class={field} /></label>
		<label class="text-sm font-medium">Message<textarea bind:value={item.message} rows="3" class="{field} h-auto py-2"></textarea></label>
	{:else if item.type === 'scene'}
		<label class="text-sm font-medium"
			>Scene
			<select bind:value={item.scene_id} class={field}>
				<option value="" disabled>Choose a scene…</option>
				{#each scenes as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
			</select>
		</label>
		{#if !scenes.length}<p class="text-xs text-muted">No scenes yet. Create one on the Automations page.</p>{/if}
	{:else if item.type === 'lua'}
		<label class="text-sm font-medium"
			>Lua
			<textarea bind:value={item.code} rows="10" spellcheck="false" class="{field} h-auto py-2 font-mono text-[13px] leading-relaxed"></textarea>
		</label>
		<p class="text-xs text-muted">
			<code>h2.state(id)</code>, <code>h2.attr(id, key)</code>, <code>h2.call("light.turn_on", {'{'}entity_id = "…"{'}'})</code>, <code>h2.notify(msg)</code>,
			<code>h2.trigger</code>. Return <code>false</code> to stop. Limited to 8 MB and 0.5 s.
		</p>
	{:else}
		<p class="text-sm text-muted">This step can only be edited as code.</p>
	{/if}

	{#if (item.type === 'time' && section === 'trigger') || (item.type === 'time' && section === 'condition')}
		<fieldset>
			<legend class="text-sm font-medium">Days (none = every day)</legend>
			<div class="mt-1.5 flex flex-wrap gap-1.5">
				{#each WEEKDAYS as d (d)}
					<button
						type="button"
						aria-pressed={(item.weekdays ?? []).includes(d)}
						class="h-9 w-11 rounded-full text-sm font-medium capitalize {(item.weekdays ?? []).includes(d) ? 'bg-accent text-accent-ink' : 'bg-surface-2 text-ink'}"
						onclick={() => toggleDay(d)}>{d}</button
					>
				{/each}
			</div>
		</fieldset>
	{/if}
</div>
