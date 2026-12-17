// Live home state: bootstraps over REST, then follows WebSocket diffs.
// Service calls update the UI optimistically and roll back if the device refuses.

import { brandIcon } from './brands';
import { get } from './api';
import { toast } from './toast.svelte';
import type { Area, Bootstrap, Device, Entity, EntityState, Floor, User } from './types';

type Result = { t: 'result'; id: number; ok: boolean; error?: string; results?: { entity_id: string; ok: boolean; error?: string }[] };
type Listener = (e: { entity_id: string; event: string; data: any }) => void;

export function applyDiff(old: EntityState | undefined, d: any): EntityState {
	const s: EntityState = old ? { ...old, a: { ...old.a } } : { v: null, a: {}, c: 0, u: 0 };
	if ('v' in d) s.v = d.v;
	if (d.c !== undefined) s.c = d.c;
	if (d.u !== undefined) s.u = d.u;
	if (d.a) Object.assign(s.a, d.a);
	if (d.r) for (const k of d.r) delete s.a[k];
	return s;
}

class Hub {
	ready = $state(false);
	user = $state<User | null>(null);
	config = $state<Bootstrap['config'] | null>(null);
	floors = $state<Floor[]>([]);
	areas = $state<Area[]>([]);
	devices = $state<Device[]>([]);
	private deviceIndex = $derived(new Map(this.devices.map(d => [d.id, d])));

	deviceBrand(e: Entity) {
		const device = this.deviceIndex.get(e.device_id ?? '');
		return brandIcon(device?.manufacturer, e.integration, device?.integration, device?.model, device?.name, e.name);
	}
	entities = $state<Record<string, Entity>>({});
	/** What the UI shows: server truth, overlaid with optimistic changes. */
	states = $state<Record<string, EntityState>>({});
	connected = $state(false);
	/** Integrations seen going offline, by name. */
	offline = $state<Record<string, boolean>>({});

	private confirmed: Record<string, EntityState> = {};
	private pending = new Map<string, number>();
	private ws: WebSocket | null = null;
	private seq = 0;
	private waiters = new Map<number, (r: Result) => void>();
	private changes = new Set<(id: string, state: EntityState) => void>();

	onChange(listener: (id: string, state: EntityState) => void) {
		this.changes.add(listener);
		return () => { this.changes.delete(listener); };
	}

	private listeners = new Set<Listener>();
	private regTimer: ReturnType<typeof setTimeout> | null = null;
	private retry = 500;
	private closed = false;

	async load() {
		const b = await get<Bootstrap>('/bootstrap');
		this.user = b.user;
		this.config = b.config;
		this.setRegistry(b);
		this.confirmed = b.states;
		this.states = { ...b.states };
		this.ready = true;
		this.connect();
	}

	private setRegistry(b: Pick<Bootstrap, 'floors' | 'areas' | 'devices' | 'entities'>) {
		this.floors = b.floors;
		this.areas = b.areas;
		this.devices = b.devices;
		const map: Record<string, Entity> = {};
		for (const e of b.entities) map[e.id] = e;
		this.entities = map;
	}

	async refreshRegistry() {
		const [floors, areas, devices, entities] = await Promise.all([
			get<Floor[]>('/floors'),
			get<Area[]>('/areas'),
			get<Device[]>('/devices'),
			get<Entity[]>('/entities')
		]);
		this.setRegistry({ floors, areas, devices, entities });
	}

	connect() {
		this.closed = false;
		const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
		const ws = new WebSocket(`${proto}//${location.host}/api/ws`);
		this.ws = ws;
		ws.onmessage = (ev) => this.handle(JSON.parse(ev.data));
		ws.onopen = () => {
			this.retry = 500;
		};
		ws.onclose = () => {
			this.connected = false;
			this.ws = null;
			for (const [, w] of this.waiters) w({ t: 'result', id: 0, ok: false, error: 'Connection lost' });
			this.waiters.clear();
			if (this.closed) return;
			setTimeout(() => this.reconnect(), this.retry);
			this.retry = Math.min(this.retry * 2, 15000);
		};
	}

	private async reconnect() {
		try {
			// The registry may have changed while we were away.
			await this.refreshRegistry();
		} catch {
			/* offline; the socket attempt below will fail and back off */
		}
		this.connect();
	}

	disconnect() {
		this.closed = true;
		this.ws?.close();
	}

	private handle(m: any) {
		switch (m.t) {
			case 'hello':
				this.connected = true;
				break;
			case 'snapshot': {
				this.confirmed = m.states;
				const next: Record<string, EntityState> = {};
				for (const [id, s] of Object.entries<EntityState>(m.states)) {
					next[id] = this.pending.has(id) ? this.states[id] ?? s : s;
				}
				this.states = next;
				break;
			}
			case 's':
				for (const [id, d] of Object.entries<any>(m.d)) {
					if (d === null) {
						delete this.confirmed[id];
						delete this.states[id];
						continue;
					}
					const previous = this.confirmed[id];
					const next = applyDiff(previous, d);
					this.confirmed[id] = next;
					if (previous && previous.v !== next.v) {
						for (const listener of this.changes) listener(id, next);
					}
					if (!this.pending.has(id)) this.states[id] = this.confirmed[id];
				}
				break;
			case 'reg':
				if (this.regTimer) clearTimeout(this.regTimer);
				this.regTimer = setTimeout(() => this.refreshRegistry().catch(() => {}), 150);
				break;
			case 'event':
				for (const l of this.listeners) l(m);
				break;
			case 'notify':
				toast(m.title ? `${m.title}: ${m.message}` : m.message, 'info', 8000);
				break;
			case 'integration':
				this.offline[m.name] = !m.online;
				break;
			case 'result':
				this.waiters.get(m.id)?.(m);
				this.waiters.delete(m.id);
				break;
		}
	}

	onEvent(l: Listener) {
		this.listeners.add(l);
		return () => this.listeners.delete(l);
	}

	private send(domain: string, service: string, ids: string[], data: Record<string, any>): Promise<Result> {
		const ws = this.ws;
		if (!ws || ws.readyState !== WebSocket.OPEN) {
			return fetch(`/api/services/${domain}/${service}`, {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({ entity_id: ids, data })
			})
				.then(async (r) => {
					const body = await r.json().catch(() => ({}));
					return { t: 'result', id: 0, ok: r.ok && r.status !== 207, error: body.error, results: body.results } as Result;
				})
				.catch(() => ({ t: 'result', id: 0, ok: false, error: 'Hydrogen is unreachable' }) as Result);
		}
		const id = ++this.seq;
		return new Promise((resolve) => {
			const timer = setTimeout(() => {
				this.waiters.delete(id);
				resolve({ t: 'result', id, ok: false, error: 'No response from Hydrogen' });
			}, 8000);
			this.waiters.set(id, (r) => {
				clearTimeout(timer);
				resolve(r);
			});
			ws.send(JSON.stringify({ t: 'call', id, domain, service, target: { entity_id: ids }, data }));
		});
	}

	/**
	 * Call a service. `optimistic` is applied to each target immediately and kept until
	 * the integration answers; on failure the server's state comes back and a toast explains.
	 */
	async call(
		domain: string,
		service: string,
		target: string | string[],
		data: Record<string, any> = {},
		optimistic?: { v?: any; a?: Record<string, any> }
	): Promise<boolean> {
		const ids = Array.isArray(target) ? target : [target];
		if (optimistic) {
			for (const id of ids) {
				this.pending.set(id, (this.pending.get(id) ?? 0) + 1);
				const cur = this.states[id] ?? { v: null, a: {}, c: 0, u: 0 };
				this.states[id] = {
					...cur,
					v: optimistic.v !== undefined ? optimistic.v : cur.v,
					a: { ...cur.a, ...(optimistic.a ?? {}) }
				};
			}
		}
		const r = await this.send(domain, service, ids, data);
		if (optimistic) {
			for (const id of ids) {
				const n = (this.pending.get(id) ?? 1) - 1;
				if (n <= 0) {
					this.pending.delete(id);
					if (this.confirmed[id]) this.states[id] = this.confirmed[id];
				} else this.pending.set(id, n);
			}
		}
		if (!r.ok) {
			const failed = r.results?.find((x) => !x.ok);
			const name = failed ? (this.entities[failed.entity_id]?.name ?? failed.entity_id) : null;
			const why = failed?.error ?? r.error ?? 'Something went wrong';
			toast(name ? `${name}: ${why}` : why, 'error');
		}
		return r.ok;
	}

	// ---- derived views ----

	entitiesIn(areaId: string | null): Entity[] {
		return Object.values(this.entities)
			.filter((e) => e.area === areaId && !e.hidden)
			.sort((a, b) => a.name.localeCompare(b.name));
	}

	deviceName(e: Entity): string | null {
		return this.deviceIndex.get(e.device_id ?? '')?.name ?? null;
	}
}

export const hub = new Hub();
