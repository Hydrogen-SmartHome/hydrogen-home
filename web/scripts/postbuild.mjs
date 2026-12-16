// Gzip build output for the core to serve pre-compressed, and enforce the JS budget.
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';

const BUILD = 'build';
const BUDGET = 150 * 1024;
const walk = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [join(d, f)]));

let total = 0;
for (const f of walk(BUILD)) {
	if (!/\.(js|css|html|svg|json|webmanifest)$/.test(f)) continue;
	const gz = gzipSync(readFileSync(f), { level: 9 });
	writeFileSync(`${f}.gz`, gz);
}

// Initial JS: everything index.html loads (single-bundle strategy means one entry).
const html = readFileSync(join(BUILD, 'index.html'), 'utf8');
const scripts = [...html.matchAll(/(?:src|href)="\/?(_app\/[^"]+\.js)"/g)].map((m) => m[1]);
for (const s of new Set(scripts)) total += statSync(join(BUILD, `${s}.gz`)).size;
const kb = (total / 1024).toFixed(1);
console.log(`initial JS: ${kb} KB gzipped (budget ${BUDGET / 1024} KB)`);
if (total > BUDGET) {
	console.error('JS budget exceeded');
	process.exit(1);
}
