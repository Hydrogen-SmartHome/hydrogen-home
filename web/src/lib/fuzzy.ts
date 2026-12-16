/** Score how well `query` matches `text` (higher is better), or -1 for no match.
 *  Characters must appear in order; word starts and consecutive runs score higher. */
export function fuzzy(query: string, text: string): number {
	const q = query.toLowerCase().replace(/\s+/g, '');
	const t = text.toLowerCase();
	if (!q) return 0;
	const direct = t.indexOf(query.toLowerCase().trim());
	if (direct >= 0) return 1000 - direct;
	let score = 0;
	let ti = 0;
	let run = 0;
	for (const ch of q) {
		const found = t.indexOf(ch, ti);
		if (found < 0) return -1;
		const wordStart = found === 0 || /[\s_\-.]/.test(t[found - 1]);
		run = found === ti ? run + 1 : 0;
		score += 10 + (wordStart ? 15 : 0) + run * 5 - Math.min(found - ti, 10);
		ti = found + 1;
	}
	return score;
}
