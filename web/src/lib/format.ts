import type { IconName } from './icons';
import type { Entity, EntityState } from './types';

export const unavailable = (s?: EntityState) => !s || s.v === 'unavailable';

/** Whether the entity is in its "active" state (lit, open, unlocked, playing...). */
export function isActive(e: Entity, s?: EntityState): boolean {
	if (!s) return false;
	switch (e.kind) {
		case 'light':
		case 'switch':
		case 'binary_sensor':
			return s.v === 'on';
		case 'cover':
			return s.v === 'open' || s.v === 'opening';
		case 'lock':
			return s.v === 'unlocked' || s.v === 'open';
		case 'media_player':
			return s.v === 'playing' || s.v === 'on';
		case 'climate':
			return s.v !== 'off' && s.v !== 'unavailable';
		default:
			return false;
	}
}

/** Entities a single tap should toggle. */
export const toggleable = (e: Entity) => e.kind === 'light' || e.kind === 'switch';

export function entityIcon(e: Entity, s?: EntityState): IconName {
	const dc = e.device_class ?? '';
	switch (e.kind) {
		case 'light':
			return 'bulb';
		case 'switch':
			return dc === 'outlet' ? 'plug' : 'power';
		case 'climate':
			return 'thermostat';
		case 'cover':
			return 'blinds';
		case 'lock':
			return s?.v === 'locked' ? 'lock' : 'unlock';
		case 'media_player':
			return 'tv';
		case 'camera':
			return 'camera';
		case 'binary_sensor':
			if (dc === 'door' || dc === 'garage_door') return s?.v === 'on' ? 'door' : 'door-closed';
			if (dc === 'window') return 'window';
			if (dc === 'motion' || dc === 'occupancy' || dc === 'presence') return 'motion';
			return 'sensor';
		case 'sensor':
			if (dc === 'temperature') return 'thermometer';
			if (dc === 'humidity') return 'droplet';
			if (dc === 'power' || dc === 'energy') return 'zap';
			return 'sensor';
	}
}

const BINARY_LABELS: Record<string, [string, string]> = {
	door: ['Open', 'Closed'],
	garage_door: ['Open', 'Closed'],
	window: ['Open', 'Closed'],
	opening: ['Open', 'Closed'],
	motion: ['Motion', 'Clear'],
	occupancy: ['Occupied', 'Clear'],
	presence: ['Home', 'Away'],
	moisture: ['Wet', 'Dry'],
	smoke: ['Smoke!', 'Clear'],
	battery: ['Low', 'Normal']
};

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace(/_/g, ' ');

export function formatNumber(n: number, unit?: string | null): string {
	const digits = Math.abs(n) >= 100 ? 0 : 1;
	const v = Number.isInteger(n) ? String(n) : n.toFixed(digits);
	if (!unit) return v;
	return unit === '%' || unit.startsWith('°') ? `${v}${unit === '%' ? '%' : '°'}` : `${v} ${unit}`;
}

export const brightnessPct = (s?: EntityState) =>
	s && typeof s.a.brightness === 'number' ? Math.max(1, Math.round((s.a.brightness / 255) * 100)) : null;

/** Short human description of the current state. */
export function stateLabel(e: Entity, s?: EntityState): string {
	if (!s || s.v === 'unavailable') return 'Unavailable';
	if (s.v === 'unknown' || s.v === null) return '—';
	switch (e.kind) {
		case 'light': {
			if (s.v !== 'on') return 'Off';
			const b = brightnessPct(s);
			return b !== null && e.capabilities?.brightness ? `${b}%` : 'On';
		}
		case 'switch':
			return s.v === 'on' ? (typeof s.a.power_w === 'number' && s.a.power_w > 0 ? `On · ${Math.round(s.a.power_w)} W` : 'On') : 'Off';
		case 'sensor':
			return typeof s.v === 'number' ? formatNumber(s.v, e.unit) : cap(String(s.v));
		case 'binary_sensor': {
			const l = BINARY_LABELS[e.device_class ?? ''] ?? ['On', 'Off'];
			return s.v === 'on' ? l[0] : l[1];
		}
		case 'cover':
			if (typeof s.a.position === 'number' && s.v === 'open' && s.a.position < 100) return `${s.a.position}% open`;
			return cap(String(s.v));
		case 'climate': {
			if (s.v === 'off') return 'Off';
			const t = s.a.temperature;
			const action = s.a.hvac_action === 'heating' ? 'Heating' : s.a.hvac_action === 'cooling' ? 'Cooling' : cap(String(s.v));
			return typeof t === 'number' ? `${action} to ${formatNumber(t)}°` : action;
		}
		case 'media_player':
			if (s.v === 'playing' && s.a.title) return s.a.title;
			return cap(String(s.v));
		default:
			return cap(String(s.v));
	}
}

export interface RoomSummary {
	temperature: number | null;
	humidity: number | null;
	lightsOn: number;
	lights: number;
	open: string[];
	unlocked: number;
	motion: boolean;
	climate: string | null;
	media: string | null;
}

const avg = (xs: number[]) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null);

export function roomSummary(entities: Entity[], states: Record<string, EntityState>): RoomSummary {
	const temps: number[] = [];
	const hums: number[] = [];
	const sum: RoomSummary = { temperature: null, humidity: null, lightsOn: 0, lights: 0, open: [], unlocked: 0, motion: false, climate: null, media: null };
	for (const e of entities) {
		const s = states[e.id];
		if (!s || s.v === 'unavailable') continue;
		if (e.kind === 'light') {
			sum.lights++;
			if (s.v === 'on') sum.lightsOn++;
		} else if (e.kind === 'sensor' && typeof s.v === 'number') {
			if (e.device_class === 'temperature') temps.push(s.v);
			if (e.device_class === 'humidity') hums.push(s.v);
		} else if (e.kind === 'binary_sensor' && s.v === 'on') {
			if (['door', 'window', 'garage_door', 'opening'].includes(e.device_class ?? '')) sum.open.push(e.name);
			if (['motion', 'occupancy', 'presence'].includes(e.device_class ?? '')) sum.motion = true;
		} else if (e.kind === 'lock' && (s.v === 'unlocked' || s.v === 'open')) {
			sum.unlocked++;
		} else if (e.kind === 'climate') {
			if (typeof s.a.current_temperature === 'number') temps.push(s.a.current_temperature);
			if (s.v !== 'off') sum.climate = s.a.hvac_action === 'heating' ? 'Heating' : s.a.hvac_action === 'cooling' ? 'Cooling' : null;
		} else if (e.kind === 'media_player' && s.v === 'playing') {
			sum.media = s.a.title ?? 'Playing';
		}
	}
	sum.temperature = avg(temps);
	sum.humidity = avg(hums);
	return sum;
}

export function areaIcon(name: string, icon?: string | null): IconName {
	if (icon) return icon as IconName;
	const n = name.toLowerCase();
	if (/living|lounge|wohn/.test(n)) return 'sofa';
	if (/bed|schlaf|guest/.test(n)) return 'bed';
	if (/kitchen|küche|dining/.test(n)) return 'cooking';
	if (/bath|shower|toilet|wc|bad/.test(n)) return 'bath';
	if (/garage|car/.test(n)) return 'car';
	if (/garden|yard|patio|terrace|balcony|outdoor/.test(n)) return 'trees';
	if (/office|study|work/.test(n)) return 'briefcase';
	if (/kid|nursery|child|baby/.test(n)) return 'baby';
	if (/hall|entry|corridor|flur/.test(n)) return 'door-closed';
	if (/stair/.test(n)) return 'stairs';
	return 'home';
}

export function greeting(d = new Date()): string {
	const h = d.getHours();
	if (h < 5) return 'Good night';
	if (h < 12) return 'Good morning';
	if (h < 18) return 'Good afternoon';
	return 'Good evening';
}

export function relativeTime(ms: number, now = Date.now()): string {
	const s = Math.round((now - ms) / 1000);
	if (s < 45) return 'just now';
	const m = Math.round(s / 60);
	if (m < 60) return `${m} min ago`;
	const h = Math.round(m / 60);
	if (h < 24) return `${h} h ago`;
	return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}
