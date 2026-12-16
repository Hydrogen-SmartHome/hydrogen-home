export interface Toast {
	id: number;
	text: string;
	tone: 'info' | 'error';
}

let next = 1;
export const toasts = $state<Toast[]>([]);

export function toast(text: string, tone: Toast['tone'] = 'info', ms = 4000) {
	const t = { id: next++, text, tone };
	toasts.push(t);
	setTimeout(() => dismiss(t.id), ms);
}

export function dismiss(id: number) {
	const i = toasts.findIndex((t) => t.id === id);
	if (i >= 0) toasts.splice(i, 1);
}
