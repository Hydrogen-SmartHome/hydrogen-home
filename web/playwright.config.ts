import { defineConfig, devices } from '@playwright/test';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// Each run gets a fresh data directory and the virtual demo home.
const data = mkdtempSync(join(tmpdir(), 'h2-e2e-'));
const port = Number(process.env.H2_E2E_PORT ?? 18200);
const bin = process.env.H2_BIN ?? '../target/release/hydrogen';

export default defineConfig({
	testDir: 'tests',
	fullyParallel: false,
	workers: 1,
	retries: 0,
	timeout: 30_000,
	reporter: [['list']],
	use: { baseURL: `http://127.0.0.1:${port}`, trace: 'retain-on-failure' },
	projects: [
		{ name: 'desktop', use: { ...devices['Desktop Chrome'] } },
		{ name: 'phone', use: { ...devices['Pixel 7'] }, grep: /@phone/, dependencies: ['desktop'] }
	],
	webServer: {
		env: { H2_ADDONS_DIR: join(data, 'addons'), H2_MARKETPLACE_REPO: 'bundled' },
		command: `${bin} --data ${data} --demo --no-mqtt --bind 127.0.0.1:${port}`,
		url: `http://127.0.0.1:${port}/api/health`,
		reuseExistingServer: false,
		timeout: 20_000
	}
});
