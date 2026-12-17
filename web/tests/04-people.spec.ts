import { expect, test } from '@playwright/test';

// Runs after 01-flows.spec.ts, which onboards "ada". Runs last: it adds people,
// which turns on the "Who's here?" picker for later page loads.
test('dashboard asks who is here, greets them and returns after the idle time', async ({ page }) => {
	await page.clock.install();
	await page.goto('/login');
	await page.getByLabel('Username').fill('ada');
	await page.getByLabel('Password').fill('correct horse battery');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Ada');

	for (const name of ['Mia', 'Jonas']) {
		const r = await page.request.post('/api/presence/people', { data: { name } });
		expect(r.ok()).toBeTruthy();
	}
	await page.evaluate(() => localStorage.setItem('h2.pickerMinutes', '2'));
	await page.reload();

	const picker = page.getByRole('dialog', { name: 'Who’s here?' });
	await expect(picker).toBeVisible();
	await picker.getByRole('button', { name: /^Mia/ }).click();
	await expect(page.getByRole('status').filter({ hasText: /^(Hello|Hallo), Mia$/ })).toBeVisible();
	await expect(picker).toBeHidden();
	await expect(page.getByRole('heading', { level: 1 })).toContainText('Mia');

	// Activity keeps the person; two quiet minutes bring the picker back.
	await page.clock.fastForward(90_000);
	await page.mouse.click(5, 300);
	await page.clock.fastForward(90_000);
	await expect(picker).toBeHidden();
	await page.clock.fastForward(60_000);
	await expect(picker).toBeVisible();

	// "Not Mia?" goes back by hand.
	await picker.getByRole('button', { name: /^Jonas/ }).click();
	await page.getByRole('button', { name: 'Not Jonas?' }).click();
	await expect(picker).toBeVisible();

	// The sticky header opens the picker from other pages too.
	await picker.getByRole('button', { name: /^Mia/ }).click();
	await page.getByRole('link', { name: 'Settings', exact: true }).first().click();
	await expect(page).toHaveURL(/\/settings/);
	await page.getByRole('button', { name: 'Switch person' }).click();
	await expect(picker).toBeVisible();

	// A fresh dashboard must ask again even before the idle timeout.
	await picker.getByRole('button', { name: /^Mia/ }).click();
	await expect(picker).toBeHidden();
	await page.reload();
	await expect(picker).toBeVisible();
});
