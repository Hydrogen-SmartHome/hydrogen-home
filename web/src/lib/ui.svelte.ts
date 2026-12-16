import type { Entity } from './types';

/** App-wide UI state: which entity's controls are open, whether the palette is up. */
export const ui = $state<{ control: Entity | null; palette: boolean; kiosk: boolean }>({
	control: null,
	palette: false,
	kiosk: false
});

export const openControls = (e: Entity) => (ui.control = e);

export type Theme = 'system' | 'light' | 'dark';

export function getTheme(): Theme {
	try {
		const t = localStorage.getItem('h2.theme');
		return t === 'light' || t === 'dark' ? t : 'system';
	} catch {
		return 'system';
	}
}

export function setTheme(t: Theme) {
	try {
		if (t === 'system') localStorage.removeItem('h2.theme');
		else localStorage.setItem('h2.theme', t);
	} catch {
		/* storage blocked: theme still applies for this visit */
	}
	if (t === 'system') delete document.documentElement.dataset.theme;
	else document.documentElement.dataset.theme = t;
}
