// Automation model helpers: plain-language rendering and templates.
// The editor works directly on the JSON object, so anything it doesn't know about
// (extra keys, unusual ordering) survives a visual edit untouched.

import { hub } from './hub.svelte';
import type { Entity, Kind } from './types';

export type Item = Record<string, any> & { type: string };
export interface AutomationConfig {
	id?: string;
	name: string;
	enabled?: boolean;
	mode?: 'restart' | 'single' | 'queued' | 'parallel';
	triggers: Item[];
	conditions?: Item[];
	actions: Item[];
	[k: string]: any;
}

export interface Summary {
	id: string;
	config: AutomationConfig;
	last_triggered: number | null;
	running: number;
}

export interface Trace {
	id: number;
	started: number;
	finished: number | null;
	trigger: any;
	outcome: 'running' | 'ok' | 'error' | 'stopped' | 'cancelled' | 'skipped';
	error?: string;
	steps: { index: number; action: string; at: number; ok: boolean; detail?: string }[];
}

/** A part of a sentence; `strong` parts are the editable values. */
export type Part = { text: string; strong?: boolean };

const ent = (id: string | undefined): Entity | undefined => (id ? hub.entities[id] : undefined);
const area = (e?: Entity) => (e?.area ? hub.areas.find((a) => a.id === e.area)?.name : undefined);

/** "Motion in Hallway", "Kitchen Lights" — the name people use, with the room when it helps. */
export function entityPhrase(id: string | undefined): string {
	const e = ent(id);
	if (!e) return id || 'something';
	const room = area(e);
	if (room && !e.name.toLowerCase().includes(room.toLowerCase()) && (e.kind === 'binary_sensor' || e.kind === 'sensor')) return `${e.name} in ${room}`;
	return e.name;
}

const STATE_WORDS: Record<string, Record<string, string>> = {
	motion: { on: 'detects motion', off: 'is clear' },
	occupancy: { on: 'is occupied', off: 'is clear' },
	presence: { on: 'is home', off: 'is away' },
	door: { on: 'opens', off: 'closes' },
	window: { on: 'opens', off: 'closes' },
	garage_door: { on: 'opens', off: 'closes' }
};

export function stateWord(id: string | undefined, v: any, becomes = true): string {
	const e = ent(id);
	const dc = e?.device_class ?? '';
	if (e?.kind === 'binary_sensor' && STATE_WORDS[dc] && (v === 'on' || v === 'off')) {
		const w = STATE_WORDS[dc][v];
		return becomes ? w : w.replace(/^detects motion$/, 'has motion').replace(/^opens$/, 'is open').replace(/^closes$/, 'is closed');
	}
	if (v === undefined || v === null) return 'changes';
	return `${becomes ? 'turns' : 'is'} ${String(v).replace('_', ' ')}`;
}

export const minutes = (s?: number | null) => {
	if (!s) return '';
	if (s % 3600 === 0) return `${s / 3600} h`;
	if (s % 60 === 0) return `${s / 60} min`;
	return s < 60 ? `${s} s` : `${Math.floor(s / 60)} min ${s % 60} s`;
};

const DAYS: Record<string, string> = { mon: 'Mon', tue: 'Tue', wed: 'Wed', thu: 'Thu', fri: 'Fri', sat: 'Sat', sun: 'Sun' };
const days = (ds?: string[]) => {
	if (!ds?.length) return '';
	const s = [...ds].sort((a, b) => Object.keys(DAYS).indexOf(a) - Object.keys(DAYS).indexOf(b)).join(',');
	if (s === 'mon,tue,wed,thu,fri') return ' on weekdays';
	if (s === 'sat,sun') return ' on weekends';
	return ` on ${ds.map((d) => DAYS[d] ?? d).join(', ')}`;
};

export function triggerParts(t: Item): Part[] {
	switch (t.type) {
		case 'state': {
			const parts: Part[] = [{ text: entityPhrase(t.entity_id), strong: true }];
			if (t.above !== undefined || t.below !== undefined) {
				const range = [t.above !== undefined ? `above ${t.above}` : '', t.below !== undefined ? `below ${t.below}` : ''].filter(Boolean).join(' and ');
				parts.push({ text: ' goes ' }, { text: range, strong: true });
			} else parts.push({ text: ' ' }, { text: stateWord(t.entity_id, t.to), strong: true });
			if (t.from !== undefined && t.from !== null) parts.push({ text: ` from ${t.from}` });
			if (t.for_s) parts.push({ text: ' for ' }, { text: minutes(t.for_s), strong: true });
			return parts;
		}
		case 'time':
			return [{ text: "it's " }, { text: t.at ?? '--:--', strong: true }, { text: days(t.weekdays) }];
		case 'sun': {
			const off = t.offset_min ? `${Math.abs(t.offset_min)} min ${t.offset_min < 0 ? 'before' : 'after'} ` : '';
			return [{ text: 'it’s ' }, { text: `${off}${t.event ?? 'sunset'}`, strong: true }];
		}
		case 'cron':
			return [{ text: 'the schedule ' }, { text: t.expr ?? '', strong: true }, { text: ' fires' }];
		case 'webhook':
			return [{ text: 'webhook ' }, { text: t.id ?? '', strong: true }, { text: ' is called' }];
		case 'event':
			return [{ text: entityPhrase(t.entity_id), strong: true }, { text: ' sends ' }, { text: t.event ?? 'any event', strong: true }];
		default:
			return [{ text: t.type }];
	}
}

export function conditionParts(c: Item): Part[] {
	switch (c.type) {
		case 'state': {
			const v = Array.isArray(c.state) ? c.state : [c.state];
			return [{ text: entityPhrase(c.entity_id), strong: true }, { text: ' ' }, { text: v.map((x: any) => stateWord(c.entity_id, x, false)).join(' or '), strong: true }, ...(c.for_s ? [{ text: ` for ${minutes(c.for_s)}` }] : [])];
		}
		case 'numeric':
			return [{ text: entityPhrase(c.entity_id), strong: true }, { text: ' is ' }, { text: [c.above !== undefined ? `above ${c.above}` : '', c.below !== undefined ? `below ${c.below}` : ''].filter(Boolean).join(' and '), strong: true }];
		case 'time': {
			if (c.after && c.before) return [{ text: 'between ' }, { text: c.after, strong: true }, { text: ' and ' }, { text: c.before, strong: true }, { text: days(c.weekdays) }];
			if (c.after) return [{ text: 'after ' }, { text: c.after, strong: true }, { text: days(c.weekdays) }];
			if (c.before) return [{ text: 'before ' }, { text: c.before, strong: true }, { text: days(c.weekdays) }];
			return [{ text: days(c.weekdays).trim() || 'any time' }];
		}
		case 'sun':
			if (c.after === 'sunset' && c.before === 'sunrise') return [{ text: 'it’s ' }, { text: 'dark', strong: true }];
			if (c.after === 'sunrise' && c.before === 'sunset') return [{ text: 'it’s ' }, { text: 'light', strong: true }];
			return [{ text: c.after ? 'after ' : 'before ' }, { text: c.after ?? c.before, strong: true }];
		case 'presence':
			return [{ text: c.present === false ? 'nobody is home' : 'someone is home', strong: true }];
		case 'and':
		case 'or':
		case 'not':
			return [{ text: `${c.type === 'not' ? 'none of' : c.type === 'or' ? 'any of' : 'all of'} ` }, { text: `${c.conditions?.length ?? 0} conditions`, strong: true }];
		default:
			return [{ text: c.type }];
	}
}

const SERVICE_WORDS: Record<string, string> = {
	turn_on: 'Turn on',
	turn_off: 'Turn off',
	toggle: 'Toggle',
	open: 'Open',
	close: 'Close',
	stop: 'Stop',
	set_position: 'Move',
	lock: 'Lock',
	unlock: 'Unlock',
	set_temperature: 'Set',
	set_mode: 'Switch',
	play: 'Play',
	pause: 'Pause',
	set_volume: 'Set volume of'
};

export function actionParts(a: Item): Part[] {
	switch (a.type) {
		case 'call': {
			const ids: string[] = [a.target?.entity_id ?? []].flat();
			const areas: string[] = [a.target?.area_id ?? []].flat();
			const who = ids.length ? ids.map(entityPhrase).join(', ') : areas.length ? `all ${a.domain}s in ${areas.map((x) => hub.areas.find((r) => r.id === x)?.name ?? x).join(', ')}` : 'nothing';
			const parts: Part[] = [{ text: `${SERVICE_WORDS[a.service] ?? a.service} ` }, { text: who, strong: true }];
			const d = a.data ?? {};
			if (d.brightness_pct !== undefined) parts.push({ text: ' at ' }, { text: `${d.brightness_pct}%`, strong: true });
			else if (d.brightness !== undefined) parts.push({ text: ' at ' }, { text: `${Math.round((d.brightness / 255) * 100)}%`, strong: true });
			if (d.position !== undefined) parts.push({ text: ' to ' }, { text: `${d.position}%`, strong: true });
			if (d.temperature !== undefined) parts.push({ text: ' to ' }, { text: `${d.temperature}°`, strong: true });
			if (d.mode !== undefined) parts.push({ text: ' to ' }, { text: d.mode, strong: true });
			return parts;
		}
		case 'delay':
			return [{ text: 'Wait ' }, { text: minutes(a.seconds) || '0 s', strong: true }];
		case 'wait': {
			const st = [a.state].flat()[0];
			const parts: Part[] = [{ text: 'Wait until ' }, { text: entityPhrase(a.entity_id), strong: true }, { text: ' ' }, { text: stateWord(a.entity_id, st, false), strong: true }];
			if (a.for_s) parts.push({ text: ' for ' }, { text: minutes(a.for_s), strong: true });
			return parts;
		}
		case 'notify':
			return [{ text: 'Notify ' }, { text: `“${a.message ?? ''}”`, strong: true }];
		case 'scene':
			return [{ text: 'Activate scene ' }, { text: sceneNames[a.scene_id] ?? a.scene_id, strong: true }];
		case 'condition':
			return [{ text: 'Continue only if ' }, ...(a.conditions ?? []).flatMap((c: Item, i: number) => (i ? [{ text: ' and ' }, ...conditionParts(c)] : conditionParts(c)))];
		case 'lua':
			return [{ text: 'Run ' }, { text: 'Lua script', strong: true }];
		default:
			return [{ text: a.type }];
	}
}

/** Filled by the automations page so scene actions read by name. */
export const sceneNames: Record<string, string> = {};

const text = (ps: Part[]) => ps.map((p) => p.text).join('');
const lower = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);

/** One-line plain-language summary of a whole automation. */
export function sentence(c: AutomationConfig): string {
	const when = c.triggers.map((t) => text(triggerParts(t))).join(' or ');
	const cond = (c.conditions ?? []).map((x) => text(conditionParts(x))).join(' and ');
	const acts = c.actions.map((a) => lower(text(actionParts(a)))).join(', then ');
	return `When ${when}${cond ? `, if ${cond}` : ''}: ${acts || 'do nothing'}.`;
}

// ---- options for editors ----

export function statesFor(kind: Kind | undefined): string[] {
	switch (kind) {
		case 'light':
		case 'switch':
		case 'binary_sensor':
			return ['on', 'off'];
		case 'cover':
			return ['open', 'closed', 'opening', 'closing'];
		case 'lock':
			return ['locked', 'unlocked', 'jammed'];
		case 'climate':
			return ['off', 'heat', 'cool', 'auto'];
		case 'media_player':
			return ['playing', 'paused', 'idle', 'off'];
		default:
			return [];
	}
}

export function stateOptionLabel(id: string | undefined, v: string): string {
	return stateWord(id, v, false).replace(/^is /, '');
}

const rid = () => Math.random().toString(36).slice(2, 10) + Math.random().toString(36).slice(2, 6);

export const TRIGGER_TEMPLATES: { label: string; icon: string; make: () => Item }[] = [
	{ label: 'A device changes', icon: 'sparkles', make: () => ({ type: 'state', entity_id: '', to: 'on' }) },
	{ label: 'At a time of day', icon: 'clock', make: () => ({ type: 'time', at: '07:00' }) },
	{ label: 'Sunrise or sunset', icon: 'sun', make: () => ({ type: 'sun', event: 'sunset', offset_min: 0 }) },
	{ label: 'A button is pressed', icon: 'power', make: () => ({ type: 'event', entity_id: '', event: 'press' }) },
	{ label: 'A webhook is called', icon: 'zap', make: () => ({ type: 'webhook', id: `hook-${rid()}` }) },
	{ label: 'On a schedule', icon: 'history', make: () => ({ type: 'cron', expr: '0 0 * * * *' }) }
];

export const CONDITION_TEMPLATES: { label: string; icon: string; make: () => Item }[] = [
	{ label: 'Only when it’s dark', icon: 'moon', make: () => ({ type: 'sun', after: 'sunset', before: 'sunrise' }) },
	{ label: 'Between two times', icon: 'clock', make: () => ({ type: 'time', after: '22:00', before: '07:00' }) },
	{ label: 'If a device is in a state', icon: 'sparkles', make: () => ({ type: 'state', entity_id: '', state: 'on' }) },
	{ label: 'If a value is above/below', icon: 'thermometer', make: () => ({ type: 'numeric', entity_id: '', above: 20 }) },
	{ label: 'If someone is home', icon: 'home', make: () => ({ type: 'presence', present: true }) }
];

export const ACTION_TEMPLATES: { label: string; icon: string; make: () => Item }[] = [
	{ label: 'Control a device', icon: 'power', make: () => ({ type: 'call', domain: 'light', service: 'turn_on', target: { entity_id: '' }, data: {} }) },
	{ label: 'Wait', icon: 'clock', make: () => ({ type: 'delay', seconds: 300 }) },
	{ label: 'Wait until…', icon: 'history', make: () => ({ type: 'wait', entity_id: '', state: 'off', for_s: 300, timeout_s: 3600 }) },
	{ label: 'Send a notification', icon: 'alert', make: () => ({ type: 'notify', message: '' }) },
	{ label: 'Activate a scene', icon: 'palette', make: () => ({ type: 'scene', scene_id: '' }) },
	{ label: 'Run a Lua script', icon: 'wand', make: () => ({ type: 'lua', code: '-- h2.state(id), h2.call("light.turn_on", {entity_id = "..."}), h2.notify(msg)\n' }) }
];

/** Starting points for a new automation. */
export const STARTERS: { label: string; detail: string; make: () => AutomationConfig }[] = [
	{
		label: 'Motion lights',
		detail: 'Light on with motion after dark, off when it’s quiet',
		make: () => ({
			name: 'Motion lights',
			mode: 'restart',
			triggers: [{ type: 'state', entity_id: '', to: 'on' }],
			conditions: [{ type: 'sun', after: 'sunset', before: 'sunrise' }],
			actions: [
				{ type: 'call', domain: 'light', service: 'turn_on', target: { entity_id: '' }, data: {} },
				{ type: 'wait', entity_id: '', state: 'off', for_s: 300, timeout_s: 3600 },
				{ type: 'call', domain: 'light', service: 'turn_off', target: { entity_id: '' }, data: {} }
			]
		})
	},
	{
		label: 'Good morning',
		detail: 'Open the blinds and warm up the house on weekdays',
		make: () => ({ name: 'Good morning', triggers: [{ type: 'time', at: '07:00', weekdays: ['mon', 'tue', 'wed', 'thu', 'fri'] }], actions: [{ type: 'call', domain: 'cover', service: 'open', target: { entity_id: '' }, data: {} }] })
	},
	{
		label: 'Window left open',
		detail: 'Get notified when a window stays open',
		make: () => ({ name: 'Window left open', triggers: [{ type: 'state', entity_id: '', to: 'on', for_s: 900 }], actions: [{ type: 'notify', message: 'A window has been open for 15 minutes' }] })
	},
	{ label: 'Start from scratch', detail: 'An empty automation', make: () => ({ name: 'New automation', triggers: [], actions: [] }) }
];
