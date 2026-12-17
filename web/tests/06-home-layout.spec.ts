import { expect, test } from '@playwright/test';

test('edit Home sections and rooms, cancel and reset @phone', async ({ page }) => {
	await page.addInitScript(() => localStorage.setItem('h2.picker', '0'));
	await page.goto('/login');
	await page.getByLabel('Username').fill('ada');
	await page.getByLabel('Password').fill('correct horse battery');
	const button = (name: string) => page.getByRole('button', { name, exact: true });
	await button('Sign in').click();
	const edit = button('Edit dashboard');
	const room = page.getByRole('link', { name: /^Living Room,/ }).first();
	await expect(room).toBeVisible();
	await edit.click();
	const dialog = page.getByRole('dialog');
	await button('Remove Living Room').click();
	const handle = button('Drag Household');
	const target = button('Drag Favorites and scenes');
	await handle.evaluate(node => node.scrollIntoView({block: 'center'}));
	const from = (await handle.boundingBox())!;
	const to = (await target.boundingBox())!;
	if (test.info().project.name === 'phone') {
		const session = await page.context().newCDPSession(page);
		for (const [type, box] of [['touchStart', from], ['touchMove', to], ['touchEnd', null]] as const) {
			await session.send('Input.dispatchTouchEvent', {
				type, touchPoints: box ? [{x: box.x + 20, y: box.y + 20}] : []
			});
		}
		await session.detach();
	} else {
		await page.mouse.move(from.x + 20, from.y + 20);
		await page.mouse.down();
		await page.mouse.move(to.x + 20, to.y + 20, { steps: 8 });
		await page.mouse.up();
	}
	await expect(dialog.locator('ul').first().locator('li').nth(3)).toContainText('Household');
	await button('Save').click();
	await expect(room).toHaveCount(0);
	await page.reload();
	await edit.click();
	await expect(button('Add back Living Room')).toBeVisible();
	await expect(dialog.locator('ul').first().locator('li').nth(3)).toContainText('Household');
	await button('Add back Living Room').click();
	await expect(button('Remove Living Room')).toBeVisible();
	await button('Drag Household').press('ArrowUp');
	await expect(dialog.locator('ul').first().locator('li').nth(2)).toContainText('Household');
	await button('Cancel').click();
	await expect(room).toHaveCount(0);
	await edit.click();
	await button('Reset layout').click();
	await button('Save').click();
	await expect(room).toBeVisible();
});
