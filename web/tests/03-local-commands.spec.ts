import { expect, test } from '@playwright/test';
import { localCommand } from '../src/lib/localCommands';
import type { Entity, Area } from '../src/lib/types';

const areas = [{ id: 'k', name: 'Kitchen' }, { id: 'b', name: 'Bedroom' }] as Area[];
const entities = [
	{ id: 'one', name: 'Lamp', area: 'k', kind: 'light', capabilities: { brightness: true } },
	{ id: 'two', name: 'Lamp', area: 'b', kind: 'light', capabilities: { brightness: true } },
	{ id: 'three', name: 'Ceiling', area: 'k', kind: 'light', capabilities: { brightness: true } },
	{ id: 'hidden', name: 'Hidden', area: 'k', kind: 'light', hidden: true },
	{ id: 'heat', name: 'Radiator', area: 'b', kind: 'climate', unit: '°C', capabilities: { max_temp: 29 } }
].map(e => ({ integration: "test", unique_id: e.id, device_id: null, area_id: e.area, icon: null, device_class: null, unit: null, hidden: false, created_at: 0, capabilities: {}, ...e })) as Entity[];
const parse = (text: string) => localCommand(text, entities, areas);

test('local commands resolve exact rooms and reject unsafe matches', () => {
	expect(parse('Turn off the kitchen lights')).toMatchObject({ service: 'turn_off', targets: [entities[0], entities[2]] });
	expect(parse('Switch the lamp in the bedroom on')).toMatchObject({ service: 'turn_on', targets: [entities[1]] });
	expect(parse('Dim kitchen lamp to 35 percent.')).toMatchObject({ data: { brightness_pct: 35 } });
	expect(parse('Set bedroom thermostat to 21 degrees')).toMatchObject({ data: { temperature: 21 } });
	for (const text of ['Turn on lamp', 'Turn off hidden', 'Turn on lmp', 'Set radiator to 45', 'Dim kitchen lamp to 120%']) {
		expect(typeof parse(text)).toBe('string');
	}
	expect(parse('coffee')).toBeNull();
});

test('preview and run a local command on the demo home', async ({ page }) => {
	await page.goto('/login');
	await page.getByLabel('Username').fill('ada');
	await page.getByLabel('Password').fill('correct horse battery');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');
	await page.keyboard.press('ControlOrMeta+k');
	const box = page.getByRole('dialog').getByRole('combobox');
	await box.fill('Turn on the missing lamp');
	await expect(page.getByText(/No matching device/)).toBeVisible();
	await box.fill('Set the floor lamp to 40%');
	await expect(page.getByRole('option', { name: /Set Floor Lamp to 40%/ })).toBeVisible();
	await box.press('Enter');
	await expect(page.getByText('Set Floor Lamp to 40% — done')).toBeVisible();
	await page.keyboard.press('ControlOrMeta+k');
	await page.getByRole('button', { name: 'Deutsch' }).click();
	await box.fill('Schalte Floor Lamp aus');
	await expect(page.getByRole('option', { name: /Floor Lamp ausschalten/ })).toBeVisible();
	await box.press('Enter');
	await expect(page.getByText('Floor Lamp ausschalten — erledigt')).toBeVisible();
	await page.reload();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');
	await page.keyboard.press('ControlOrMeta+k');
	await expect(page.getByRole('button', { name: 'Deutsch' })).toHaveAttribute('aria-pressed', 'true');
	await expect(page.getByRole('button', { name: 'Diktieren' })).toBeVisible();
});

test('German room commands, dimming, decimal temperatures and blinds', () => {
	const rooms = [{ ...areas[0], name: 'Küche' }, { ...areas[1], name: 'Schlafzimmer' }];
	const devices = [...entities, { ...entities[0], id: 'blind', name: 'Rollo', kind: 'cover' as const }];
	const german = (input: string) => localCommand(input, devices, rooms, 'de');
	expect(german('Schalte bitte das Licht in der Küche aus.')).toMatchObject({
		service: 'turn_off', targets: [entities[0], entities[2]], title: '2 Lampen ausschalten'
	});
	expect(german('Dimme das Küchenlicht auf 35 Prozent')).toMatchObject({ data: { brightness_pct: 35 } });
	expect(german('Dimme das Licht in der Küche auf 35 Prozent')).toMatchObject({ data: { brightness_pct: 35 } });
	expect(german('Stelle die Heizung im Schlafzimmer auf 21,5 Grad')).toMatchObject({
		service: 'set_temperature', data: { temperature: 21.5 }, title: 'Radiator auf 21,5 °C'
	});
	expect(german('Öffne das Rollo in der Küche')).toMatchObject({ service: 'open' });
	expect(german('Mach alle Lampen an')).toMatchObject({ service: 'turn_on', targets: entities.slice(0, 3) });
	expect(german('Schalte Lamp an')).toContain('Mehrere Geräte');
});
