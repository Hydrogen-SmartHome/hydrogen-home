import { expect, test } from '@playwright/test';

// Runs after 01-flows.spec.ts, which onboards "ada".
test.beforeEach(async ({ page }) => {
	await page.addInitScript(() => localStorage.setItem('h2.picker', '0'));
	await page.goto('/login');
	await page.getByLabel('Username').fill('ada');
	await page.getByLabel('Password').fill('correct horse battery');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');
});

test('wall panel mode can be left again', async ({ page }) => {
	await page.goto('/?kiosk');
	await expect(page.getByRole('navigation', { name: 'Main' })).toBeHidden();
	await page.reload(); // sticks for the tab
	await expect(page.getByRole('navigation', { name: 'Main' })).toBeHidden();
	await page.getByRole('button', { name: 'Exit wall panel' }).click();
	await expect(page.getByRole('link', { name: 'Settings', exact: true })).toBeVisible();
	await page.reload();
	await expect(page.getByRole('link', { name: 'Settings', exact: true })).toBeVisible();
});

test('header fits medium widths with settings and search on screen', async ({ page }) => {
	for (const width of [375, 640, 700, 820, 1024]) {
		await page.setViewportSize({ width, height: 700 });
		const settings = page.getByRole('banner').getByRole('link', { name: 'Settings' });
		await expect(settings).toBeInViewport({ ratio: 1 });
		await expect(page.getByRole('button', { name: 'Search' })).toBeInViewport({ ratio: 1 });
		expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
	}
});

test('settings opens from the header and wall panel @phone', async ({ page }) => {
	await page.getByRole('link', { name: 'Settings', exact: true }).click();
	await expect(page).toHaveURL(/\/settings$/);
	await page.goto('/?kiosk');
	await page.getByRole('button', { name: 'Settings', exact: true }).click();
	await expect(page).toHaveURL(/\/settings$/);
	await expect(page.getByRole('navigation', { name: 'Main' })).toBeVisible();
});
