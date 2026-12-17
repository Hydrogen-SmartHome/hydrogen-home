import { expect, test } from '@playwright/test';

test('admin can customize the dashboard house and restore the original', async ({page}) => {
	await page.goto('/login');
	await page.getByLabel('Username').fill('ada');
	await page.getByLabel('Password').fill('correct horse battery');
	await page.getByRole('button', {name:'Sign in'}).click();
	await expect(page.getByRole('heading', {level:1})).toContainText('Ada');

	const button = (name:string) => page.getByRole('button', {name, exact:true});
	const {digest} = await (await page.request.get('/api/marketplace')).json();
	const installed = await page.request.post('/api/marketplace/sigenergy', {data:{digest}});
	expect(installed.ok()).toBeTruthy();
	await page.goto('/settings#addons');
	await button('Customize house').click();
	await button('Design a house').click();
	await page.getByLabel('Siding').fill('#cc0088');
	await page.getByLabel('Edit power lines').check();
	await button('Clear line').click();
	for (const x of [100,150]) {
		await button('Add point to power line').click({position:{x,y:130}});
	}
	await button('Save house').click();
	await expect(page.getByText('House saved for everyone.')).toBeVisible();
	const design = await (await page.request.get('/api/house/design')).json();
	expect(design.colors[0]).toBe('#cc0088');
	expect(design.paths[0]).toMatch(/^M\d+ \d+ L\d+ \d+$/);
	await page.goto('/energy');
	await expect(page.getByLabel('Sigenergy power flow')).toHaveCount(0);

	await page.goto('/settings#addons');
	await button('Customize house').click();
	await expect(page.getByLabel('Siding')).toHaveValue('#cc0088');
	await button('Restore original').click();
	await button('Save house').click();
	await expect(page.getByText('House saved for everyone.')).toBeVisible();
	expect(await (await page.request.get('/api/house/design')).json()).toBeNull();
});
