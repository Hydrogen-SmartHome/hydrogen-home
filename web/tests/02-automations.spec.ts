import { expect, test, type Page } from '@playwright/test';

// Runs after 01-flows.spec.ts, which onboards "ada".
async function login(page: Page) {
	await page.goto('/login');
	await page.getByLabel('Username').fill('ada');
	await page.getByLabel('Password').fill('correct horse battery');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');
}

test.describe.serial('automations', () => {
	test('build an automation visually from a starter', async ({ page }) => {
		await login(page);
		await page.goto('/automations');
		await page.getByRole('link', { name: 'New' }).click();
		await page.getByRole('button', { name: /^Window left open/ }).click();

		// Fill in the trigger's device.
		await page.getByRole('button', { name: /^something turns on for 15 min/ }).click();
		await page.getByLabel('Device').selectOption({ label: 'Window' });
		await page.getByRole('button', { name: 'Done' }).click();

		const summary = page.locator('p[aria-live="polite"]');
		await expect(summary).toHaveText('When Window in Bedroom opens for 15 min: notify “A window has been open for 15 minutes”.');

		// Add a condition from the menu.
		await page.getByRole('button', { name: 'Optional: add conditions' }).click();
		await page.getByRole('button', { name: 'Only when it’s dark' }).click();
		await page.getByRole('button', { name: 'Done' }).click();
		await expect(summary).toContainText('if it’s dark');

		await page.getByRole('button', { name: 'Save' }).click();
		await expect(page).toHaveURL(/\/automations\/window_left_open$/);
		await page.goto('/automations');
		await expect(page.getByText('When Window in Bedroom opens for 15 min, if it’s dark: notify')).toBeVisible();
	});

	test('code view round-trips without losing anything', async ({ page }) => {
		await login(page);
		await page.goto('/automations/window_left_open');
		await page.getByRole('tab', { name: 'Code' }).click();
		const editor = page.getByLabel('Automation JSON');
		const json = JSON.parse(await editor.inputValue());
		json.ui = { pinned: true, color: 'teal' };
		json.actions[0].message = 'Close the bedroom window';
		await editor.fill(JSON.stringify(json, null, 2));
		await expect(page.getByRole('status').filter({ hasText: 'Valid' })).toBeVisible();

		await page.getByRole('tab', { name: 'Visual' }).click();
		await expect(page.getByRole('button', { name: /Notify “Close the bedroom window”/ })).toBeVisible();
		await page.getByLabel('Automation name').fill('Bedroom window reminder');
		await page.getByRole('button', { name: 'Save' }).click();
		await expect(page.getByText('Saved')).toBeVisible();

		await page.reload();
		await page.getByRole('tab', { name: 'Code' }).click();
		const saved = JSON.parse(await page.getByLabel('Automation JSON').inputValue());
		expect(saved.ui).toEqual({ pinned: true, color: 'teal' });
		expect(saved.name).toBe('Bedroom window reminder');
		expect(Object.keys(saved)).toEqual(Object.keys({ ...json, name: '' }).filter((k) => k in saved));

		// Invalid code is caught before saving.
		await page.getByLabel('Automation JSON').fill('{"name": "x", "triggers": [{"type": "time", "at": "7"}], "actions": []}');
		await expect(page.getByRole('status').filter({ hasText: 'HH:MM' })).toBeVisible();
	});

	test('run an automation by hand and see the trace', async ({ page }) => {
		await login(page);
		await page.goto('/automations/window_left_open');
		await page.getByRole('button', { name: 'Run now' }).click();
		await expect(page.getByText('Close the bedroom window').last()).toBeVisible(); // the notify toast
		await page.getByRole('button', { name: 'Refresh' }).click();
		await expect(page.locator('summary').filter({ hasText: 'ok' }).first()).toBeVisible();
	});

	test('scenes: save and apply', async ({ page }) => {
		await login(page);
		await page.goto('/automations');
		await page.getByRole('button', { name: 'New scene' }).click();
		await page.getByLabel('Name').fill('Reading');
		await page.locator('#main').getByText('Floor Lamp').click();
		await page.getByRole('button', { name: 'Save scene with 1 device' }).click();
		await expect(page.getByRole('button', { name: 'Activate Reading' })).toBeVisible();
		await page.getByRole('button', { name: 'Activate Reading' }).click();
		await expect(page.getByText('Reading on')).toBeVisible();
	});
});
