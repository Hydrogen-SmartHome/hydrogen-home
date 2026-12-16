import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

const core = process.env.H2_CORE ?? 'http://127.0.0.1:8123';

export default defineConfig({
	plugins: [tailwindcss(), sveltekit()],
	server: {
		proxy: {
			'/api': { target: core, ws: true, changeOrigin: true },
			'/metrics': core
		}
	},
	build: { target: 'es2020', reportCompressedSize: false }
});
