import type { icons } from './icons';

export type CardType = 'entity' | 'history' | 'camera' | 'scene' | 'heading' | 'energy' | 'people';

export interface Card {
	id: string;
	type: CardType;
	entity_id?: string;
	scene_id?: string;
	title?: string;
	hours?: number;
	w: number;
	h: number;
}

export interface Layouts {
	phone: Card[];
	panel: Card[];
	panel_columns: number;
}

export interface Dashboard {
	id: string;
	name: string;
	icon: string | null;
	draft?: Layouts;
	published: Layouts | null;
	updated_at: number;
	published_at: number | null;
	unpublished_changes: boolean;
}

export interface Summary {
	id: string;
	name: string;
	icon: string | null;
	published: boolean;
	unpublished_changes: boolean;
	updated_at: number;
	published_at: number | null;
}

export const CARD_TYPES: { type: CardType; label: string; icon: keyof typeof icons; w: number; h: number }[] = [
	{ type: 'entity', label: 'Device', icon: 'bulb', w: 1, h: 1 },
	{ type: 'history', label: 'Graph', icon: 'chart', w: 2, h: 2 },
	{ type: 'camera', label: 'Camera', icon: 'camera', w: 2, h: 2 },
	{ type: 'scene', label: 'Scene', icon: 'palette', w: 1, h: 1 },
	{ type: 'heading', label: 'Heading', icon: 'pencil', w: 2, h: 1 },
	{ type: 'energy', label: 'Energy today', icon: 'zap', w: 2, h: 1 },
	{ type: 'people', label: 'Who’s home', icon: 'users', w: 2, h: 1 }
];

export const newCardId = () => Math.random().toString(36).slice(2, 10);

/** Wall panel layout when the screen is wide enough, unless the URL asks otherwise. */
export function pickLayout(url: URL, width: number): 'phone' | 'panel' {
	const want = url.searchParams.get('layout');
	if (want === 'phone' || want === 'panel') return want;
	return width >= 900 ? 'panel' : 'phone';
}
