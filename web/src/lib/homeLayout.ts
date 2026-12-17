export const sections = {
	fryers: 'COSORI air fryers',
	energy: 'Sigenergy house',
	household: 'Household',
	shortcuts: 'Favorites and scenes',
	rooms: 'Rooms',
	insights: 'Insights and activity'
};

export type Layout = { sections: string[]; rooms: string[]; hidden: string[] };
export const emptyLayout = (): Layout => ({ sections: [], rooms: [], hidden: [] });

// Keep saved order while adding rooms and sections introduced since the last edit.
export function ordered(saved: string[], available: string[]) {
	const ids = new Set(available);
	return [...new Set([...saved.filter(id => ids.has(id)), ...available])];
}

export function readLayout(key: string): Layout {
	try {
		const data = JSON.parse(localStorage.getItem(key) ?? 'null');
		if (data && ['sections', 'rooms', 'hidden'].every(k =>
			Array.isArray(data[k]) && data[k].every((v: unknown) => typeof v === 'string'))) return data;
	} catch { /* Invalid or blocked storage. */ }
	return emptyLayout();
}

export function reordered(ids: string[], from: string, to: string) {
	const next = [...ids];
	const start = ids.indexOf(from), end = ids.indexOf(to);
	if (start >= 0 && end >= 0) next.splice(end, 0, ...next.splice(start, 1));
	return next;
}
