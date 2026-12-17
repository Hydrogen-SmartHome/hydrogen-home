import type { Area, Entity } from './types';

type Command = {
	title: string;
	targets: Entity[];
	service: string;
	data: Record<string, number>;
};
const normalize = (text: string) => text.toLowerCase().trim().replace(/\s+/g, ' ').replace(/^the /, '');

/** An unmatched command must never fall through to a fuzzy device toggle. */
export function localCommand(input: string, entities: Entity[], areas: Area[]): Command | string | null {
	const text = normalize(input).replace(/[.!?]+$/, '').replace(/^please /, '');
	const power = text.match(/^(?:turn|switch) (on|off) (.+)$/);
	const suffix = text.match(/^(?:turn|switch) (.+) (on|off)$/);
	const set = text.match(/^(?:set|dim) (.+) to (\d+(?:\.\d+)?)\s*(%|percent|degrees?|°|°c|°f|degrees celsius|degrees fahrenheit)?$/);
	const cover = text.match(/^(open|close) (.+)$/);
	if (!power && !suffix && !set && !cover) {
		return /^(turn|switch|set|dim|open|close) /.test(text) && text !== 'switch theme'
			? 'Try “Turn on the floor lamp” or “Set kitchen lights to 40%”.' : null;
	}
	const target = normalize(power?.[2] ?? suffix?.[1] ?? set?.[1] ?? cover![2]);
	const value = Number(set?.[2]);
	const percent = set && (['%', 'percent'].includes(set[3]) || text.startsWith('dim '));
	const kind = cover ? 'cover' : set ? (percent ? 'light' : 'climate') : undefined;
	const eligible = entities.filter(e => !e.hidden && (kind ? e.kind === kind : ['light', 'switch'].includes(e.kind)));
	const rooms = new Map(areas.map(a => [a.id, normalize(a.name)]));
	const matches = (name: string, room?: string) => target === name || !!room && [
		room + ' ' + name, name + ' in ' + room, name + ' in the ' + room
	].includes(target);
	const named = eligible.filter(e => matches(normalize(e.name), rooms.get(e.area ?? '')));
	const group = eligible.filter(e => {
		const room = rooms.get(e.area ?? '');
		if (e.kind === 'light') return target === 'all lights' || !!room &&
			['lights', 'all lights'].some(n => target !== n && matches(n, room));
		const type = e.kind === 'climate' ? 'thermostat' : e.kind === 'cover' ? 'blinds' : 'switch';
		return !!room && target !== type && matches(type, room);
	});
	const targets = group.length && group.every(e => e.kind === 'light') ? group : named.length ? named : group;
	if (!targets.length) return 'No matching device. Check the name and room.';
	if (targets.length > 1 && targets !== group) return 'Several devices match. Include the room name.';
	if (targets.length > 1 && (targets[0].kind !== 'light' || (target !== 'all lights' && new Set(targets.map(e => e.area)).size > 1)))
		return 'Several devices match. Use a more specific name.';
	const name = targets.length > 1 ? targets.length + ' lights' : targets[0].name;
	if (percent) {
		if (value > 100 || targets.some(e => !e.capabilities?.brightness)) return 'Choose dimmable lights and a brightness from 0 to 100%.';
		return { targets, service: value ? 'turn_on' : 'turn_off', data: value ? { brightness_pct: value } : {}, title: 'Set ' + name + ' to ' + value + '%' };
	}
	if (set) {
		const { capabilities: caps, unit } = targets[0];
		const requested = set[3] ?? '';
		if ((/celsius|°c/.test(requested) && unit !== '°C') || (/fahrenheit|°f/.test(requested) && unit !== '°F'))
			return 'Use the thermostat’s configured unit.';
		if (value < (caps?.min_temp ?? 5) || value > (caps?.max_temp ?? (unit === '°F' ? 95 : 35)))
			return 'Temperature is outside the thermostat range.';
		return { targets, service: 'set_temperature', data: { temperature: value }, title: 'Set ' + name + ' to ' + value + (unit ?? '°') };
	}
	const action = cover?.[1] ?? power?.[1] ?? suffix![2];
	const verb = cover ? action : 'turn ' + action;
	return { targets, service: cover ? action : 'turn_' + action, data: {}, title: verb[0].toUpperCase() + verb.slice(1) + ' ' + name };
}
