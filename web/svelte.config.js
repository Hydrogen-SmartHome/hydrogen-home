import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/** @type {import('@sveltejs/kit').Config} */
export default {
	preprocess: vitePreprocess(),
	kit: {
		// Single-page app: the core serves index.html for unknown routes.
		adapter: adapter({ pages: 'build', assets: 'build', fallback: 'index.html', precompress: false }),
		serviceWorker: { register: false },
		output: { bundleStrategy: 'single' }
	}
};
