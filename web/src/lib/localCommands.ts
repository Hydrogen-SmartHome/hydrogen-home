import type { Area, Entity } from './types';

type Command = {
	title: string;
	targets: Entity[];
	service: string;
	data: Record<string, number>;
};
export type Language = 'de' | 'en';
export const locales = { de: 'de-DE', en: 'en-US' };

const normalize = (text: string) => text.toLowerCase().trim().replace(/\s+/g, ' ').replace(/^(the|der|die|das|den) /, '');

/** An unmatched command must never fall through to a fuzzy device toggle. */
export function localCommand(input: string, entities: Entity[], areas: Area[], language: Language = 'en'): Command | string | null {
	const de = language === 'de';
	const text = normalize(input).replace(/[.!?]+$/, '').replace(/^(please|bitte) /, '').replace(/ bitte$/, '').replace(/^(\S+) bitte /, '$1 ');
	const power = text.match(/^(?:turn|switch) (on|off) (.+)$/);
	const germanPower = text.match(/^(?:schalt|schalte|mach|mache|stell|stelle) (.+) (an|ein|aus)$/);
	const suffix = germanPower ? ['', germanPower[1], germanPower[2] === 'aus' ? 'off' : 'on'] : text.match(/^(?:turn|switch) (.+) (on|off)$/);
	const germanSet = text.match(/^(?:stell|stelle|setz|setze|dimm|dimme|regel|regle) (.+) auf (\d+(?:[.,]\d+)?)\s*(%|prozent|grad(?: celsius| fahrenheit)?|°|°c|°f)?$/);
	const set = germanSet ?? text.match(/^(?:set|dim) (.+) to (\d+(?:\.\d+)?)\s*(%|percent|degrees?|°|°c|°f|degrees celsius|degrees fahrenheit)?$/);
	const germanCover = text.match(/^(öffne|oeffne|schließe|schliesse) (.+)$/);
	const cover = germanCover ? ['', germanCover[1].startsWith('sch') ? 'close' : 'open', germanCover[2]] : text.match(/^(open|close) (.+)$/);
	if (!power && !suffix && !set && !cover) {
		return /^(turn|switch|set|dim|open|close|schalte?|mache?|stelle?|setze?|dimme?|öffne|oeffne|schließe|schliesse) /.test(text) && text !== 'switch theme'
			? de ? 'Versuche „Schalte die Stehlampe ein“ oder „Dimme das Licht in der Küche auf 40 Prozent“.' : 'Try “Turn on the floor lamp” or “Set kitchen lights to 40%”.' : null;
	}
	const target = normalize(power?.[2] ?? suffix?.[1] ?? set?.[1] ?? cover![2]);
	const value = Number(set?.[2].replace(',', '.'));
	const percent = set && (['%', 'percent', 'prozent'].includes(set[3]) || /^dim(?:me?)? /.test(text));
	const kind = cover ? 'cover' : set ? (percent ? 'light' : 'climate') : undefined;
	const eligible = entities.filter(e => !e.hidden && (kind ? e.kind === kind : ['light', 'switch'].includes(e.kind)));
	const rooms = new Map(areas.map(a => [a.id, normalize(a.name)]));
	const matches = (name: string, room?: string) => target === name || !!room && [
		room + ' ' + name, name + ' in ' + room, name + ' in the ' + room, name + ' im ' + room,
		name + ' in der ' + room, name + ' in dem ' + room, room + name, room + '-' + name, ...(room.endsWith('e') ? [room + 'n' + name] : [])
	].includes(target);
	const named = eligible.filter(e => matches(normalize(e.name), rooms.get(e.area ?? '')));
	const allLights = ['all lights', 'alle lichter', 'alle lampen'].includes(target);
	const group = eligible.filter(e => {
		const room = rooms.get(e.area ?? '');
		if (e.kind === 'light') return allLights || !!room &&
			['lights', 'all lights', 'licht', 'lichter', 'lampen', 'alle lichter', 'alle lampen'].some(n => target !== n && matches(n, room));
		const types = e.kind === 'climate' ? ['thermostat', 'heizung', 'temperatur'] :
			e.kind === 'cover' ? ['blinds', 'rollo', 'rollläden', 'rollladen', 'jalousien'] : ['switch', 'schalter'];
		return !!room && types.some(type => target !== type && matches(type, room));
	});
	const targets = group.length && group.every(e => e.kind === 'light') ? group : named.length ? named : group;
	if (!targets.length) return de ? 'Kein passendes Gerät gefunden. Prüfe den Namen und den Raum.' : 'No matching device. Check the name and room.';
	if (targets.length > 1 && targets !== group) return de ? 'Mehrere Geräte gefunden. Bitte gib Gerät und Raum genauer an.' : 'Several devices match. Include the room name.';
	if (targets.length > 1 && (targets[0].kind !== 'light' || (!allLights && new Set(targets.map(e => e.area)).size > 1)))
		return de ? 'Mehrere Geräte gefunden. Bitte gib Gerät und Raum genauer an.' : 'Several devices match. Use a more specific name.';
	const name = targets.length > 1 ? targets.length + (de ? ' Lampen' : ' lights') : targets[0].name;
	const setTitle = (unit: string) => de ? name + ' auf ' + value.toLocaleString('de-DE') + ' ' + unit :
		'Set ' + name + ' to ' + value + unit;
	if (percent) {
		if (value > 100 || targets.some(e => !e.capabilities?.brightness)) return de ? 'Wähle dimmbare Lampen und eine Helligkeit zwischen 0 und 100 %.' : 'Choose dimmable lights and a brightness from 0 to 100%.';
		return { targets, service: value ? 'turn_on' : 'turn_off', data: value ? { brightness_pct: value } : {}, title: setTitle('%') };
	}
	if (set) {
		const { capabilities: caps, unit } = targets[0];
		const requested = set[3] ?? '';
		if ((/celsius|°c/.test(requested) && unit !== '°C') || (/fahrenheit|°f/.test(requested) && unit !== '°F'))
			return de ? 'Verwende die eingestellte Einheit des Thermostats.' : 'Use the thermostat’s configured unit.';
		if (value < (caps?.min_temp ?? 5) || value > (caps?.max_temp ?? (unit === '°F' ? 95 : 35)))
			return de ? 'Die Temperatur liegt außerhalb des zulässigen Bereichs.' : 'Temperature is outside the thermostat range.';
		return { targets, service: 'set_temperature', data: { temperature: value }, title: setTitle(unit ?? '°') };
	}
	const action = cover?.[1] ?? power?.[1] ?? suffix![2];
	const germanVerb = action === 'on' ? 'einschalten' : action === 'off' ? 'ausschalten' : action === 'open' ? 'öffnen' : 'schließen';
	const verb = cover ? action : 'turn ' + action;
	return { targets, service: cover ? action : 'turn_' + action, data: {}, title: de ? name + ' ' + germanVerb : verb[0].toUpperCase() + verb.slice(1) + ' ' + name };
}
