import { expect, test, type Page } from '@playwright/test';

const USER = { name: 'Ada', username: 'ada', password: 'correct horse battery' };

async function login(page: Page) {
	await page.goto('/login');
	await page.getByLabel('Username').fill(USER.username);
	await page.getByLabel('Password').fill(USER.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');
}

test.describe.serial('core flows', () => {
	test('onboarding creates the account, location and rooms', async ({ page }) => {
		await page.goto('/');
		await expect(page).toHaveURL(/\/onboarding/);
		await page.getByLabel('Your name').fill(USER.name);
		await page.getByLabel('Username').fill(USER.username);
		await page.getByLabel('Password', { exact: true }).fill(USER.password);
		await page.getByLabel('Confirm password').fill(USER.password);
		await page.getByRole('button', { name: 'Create account' }).click();

		await expect(page.getByRole('heading', { name: 'Where is home?' })).toBeVisible();
		await page.getByLabel('Latitude').fill('52.52');
		await page.getByLabel('Longitude').fill('13.405');
		await page.getByRole('button', { name: 'Continue' }).click();

		await expect(page.getByRole('heading', { name: 'Finding your devices' })).toBeVisible();
		await expect(page.getByText('devices found so far')).toBeVisible();
		await page.getByRole('button', { name: 'Continue' }).click();

		await expect(page.getByRole('heading', { name: 'Your rooms' })).toBeVisible();
		// The demo devices suggested their rooms; add one more.
		await expect(page.getByRole('button', { name: 'Living Room', pressed: true })).toBeVisible();
		await page.getByRole('button', { name: 'Office' }).click();
		await page.getByRole('button', { name: 'Finish' }).click();

		await expect(page).toHaveURL('/');
		await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');
	});

	test('home shows rooms at a glance and toggles a room’s lights', async ({ page }) => {
		await login(page);
		const living = page.getByRole('link', { name: /^Living Room/ });
		await expect(living).toBeVisible();
		await expect(page.getByRole('link', { name: /^Bedroom.*Window open/ })).toBeVisible();

		const kitchenLights = page.getByRole('button', { name: 'Turn on all lights in Kitchen' });
		await kitchenLights.click();
		await expect(page.getByRole('button', { name: 'Turn off all lights in Kitchen' })).toHaveAttribute('aria-pressed', 'true');
	});

	test('room tiles toggle and the light sheet sets brightness', async ({ page }) => {
		await login(page);
		await page.getByRole('link', { name: /^Hallway/ }).click();
		await expect(page.getByRole('heading', { name: 'Hallway' })).toBeVisible();

		const tile = page.getByRole('button', { name: /^Hallway Lights, Off/ });
		await tile.click();
		await expect(page.getByRole('button', { name: /^Hallway Lights, \d+%/ })).toHaveAttribute('aria-pressed', 'true');

		await page.getByRole('button', { name: 'More controls for Hallway Lights' }).click();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByRole('heading', { name: 'Hallway Lights' })).toBeVisible();
		const slider = dialog.getByRole('slider', { name: 'Brightness' });
		await slider.focus();
		await page.keyboard.press('Home');
		await page.keyboard.press('PageUp');
		await page.keyboard.press('PageUp');
		await page.keyboard.press('PageUp');
		await expect(slider).toHaveAttribute('aria-valuenow', '30');
		await expect(dialog.getByText('30%').first()).toBeVisible();
		await page.keyboard.press('Escape');
		await expect(page.getByRole('button', { name: /^Hallway Lights, 30%/ })).toBeVisible();
	});

	test('thermostat and lock controls', async ({ page }) => {
		await login(page);
		await page.goto('/room/bedroom');
		await page.getByRole('button', { name: /^Thermostat/ }).click();
		const dial = page.getByRole('slider', { name: 'Target temperature' });
		await expect(dial).toHaveAttribute('aria-valuenow', '20.5');
		await page.getByRole('button', { name: 'Raise by 0.5°' }).click();
		await page.getByRole('button', { name: 'Raise by 0.5°' }).click();
		await expect(dial).toHaveAttribute('aria-valuenow', '21.5');
		await page.keyboard.press('Escape');
		await expect(page.getByRole('button', { name: /^Thermostat, Heating to 21.5°/ })).toBeVisible();

		await page.goto('/room/hallway');
		await page.getByRole('button', { name: /^Front Door, Locked/ }).click();
		await page.getByRole('dialog').getByRole('button', { name: 'Unlock' }).click();
		await page.keyboard.press('Escape');
		await expect(page.getByRole('button', { name: /^Front Door, Unlocked/ })).toBeVisible();
	});

	test('command palette finds and controls any entity', async ({ page }) => {
		await login(page);
		await page.keyboard.press('ControlOrMeta+k');
		const box = page.getByRole('dialog').getByRole('combobox');
		await expect(box).toBeFocused();
		await box.fill('coffee');
		await expect(page.getByRole('option', { name: /^Coffee Machine Kitchen/ })).toHaveAttribute('aria-selected', 'true');
		await page.keyboard.press('Enter');
		await page.goto('/room/kitchen');
		await expect(page.getByRole('button', { name: /^Coffee Machine, On/ })).toBeVisible();

		await page.keyboard.press('ControlOrMeta+k');
		await page.getByRole('dialog').getByRole('combobox').fill('bedrm');
		await page.keyboard.press('Enter');
		await expect(page).toHaveURL('/room/bedroom');
	});

	test('wrong password is refused', async ({ page }) => {
		await page.goto('/login');
		await page.getByLabel('Username').fill(USER.username);
		await page.getByLabel('Password').fill('nope nope nope');
		await page.getByRole('button', { name: 'Sign in' }).click();
		await expect(page.getByRole('alert')).toHaveText('wrong username or password');
	});

	test('phone layout @phone', async ({ page }) => {
		await login(page);
		const card = page.getByRole('link', { name: /^Kitchen/ });
		await expect(card).toBeVisible();
		const box = await card.boundingBox();
		expect(box!.width).toBeGreaterThan(300);
		// No horizontal scrolling at phone width.
		const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
		expect(overflow).toBeLessThanOrEqual(0);
	});
});

test('Home shortcuts, activity and room diagnostics', async ({ page }) => {
	await page.route('**/api/scenes', route => route.fulfill({ json: [{ id: 'movie', name: 'Movie Night' }] }));
	await page.route('**/api/scenes/movie/apply', route => route.fulfill({
		json: { results: [{ entity_id: 'light.missing', ok: false, error: 'Offline' }] }
	}));
	await page.route('**/api/history/**', route => route.fulfill({
		json: { resolution: 'raw', points: [[Date.now() - 3600000, 20], [Date.now() - 1800000, null], [Date.now() - 600000, 21]] }
	}));
	await login(page);
	await page.getByRole('button', { name: 'Add favorites' }).click();
	await page.getByRole('checkbox', { name: /Floor Lamp/ }).check();
	await page.getByRole('checkbox', { name: /Kitchen Lights/ }).check();
	await page.getByLabel('Move Kitchen Lights up').click();
	await page.getByRole('dialog').getByLabel('Close').click();
	await page.reload();
	const tiles = page.locator('section').filter({ has: page.getByRole('heading', { name: 'Favorites' }) });
	await expect(tiles.getByRole('button', { name: /tap to toggle/ }).first()).toHaveAccessibleName(/Kitchen Lights/);
	await tiles.getByRole('button', { name: /Floor Lamp,/ }).click();
	await expect(page.getByText(/Floor Lamp turned/)).toBeVisible();
	await page.getByLabel('Filter activity by room').selectOption({ label: 'Kitchen' });
	await expect(page.getByText(/Floor Lamp turned/)).toHaveCount(0);
	await page.getByRole('button', { name: 'Movie Night' }).click();
	await expect(page.getByText('light.missing — Offline')).toBeVisible();
	await expect(page.getByRole('heading', { name: 'Room health' })).toBeVisible();
	const paths = page.getByRole('img', { name: /Temperature history/ }).locator('path');
	await expect(paths).toHaveCount(2);
	await expect(paths.first()).toHaveAttribute('d', /M.*H.*M.*H600/);
	const slider = page.getByRole('slider', { name: 'Compare temperatures at time' });
	await expect(page.getByText('21.0°C', { exact: true })).toHaveCount(2);
	await slider.fill('1420');
	await expect(page.getByText('No reading', { exact: true })).toHaveCount(2);
	await slider.fill('1395');
	await expect(page.getByText('20.0°C', { exact: true })).toHaveCount(2);
});
