// "Who's here?" on shared screens: the dashboard starts on a picker of the household's
// people, greets whoever taps their name, and goes back to the picker after a quiet spell.
// Everything here is per device: a wall tablet wants it, a personal phone may not.
import { get } from './api';

const ENABLED = 'h2.picker';
const MINUTES = 'h2.pickerMinutes';
const CURRENT = 'h2.person';

export type Person = { id: string; name: string; state: string | null; is_me?: boolean };

function read(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}
function write(key: string, value: string | null) {
	try {
		if (value === null) localStorage.removeItem(key);
		else localStorage.setItem(key, value);
	} catch {
		/* storage blocked: the setting lasts for this visit */
	}
}

/** "Hallo" for German browsers, "Hello" otherwise. */
export const hello = () => (typeof navigator !== 'undefined' && navigator.language?.toLowerCase().startsWith('de') ? 'Hallo' : 'Hello');

class People {
	list = $state<Person[]>([]);
	loaded = $state(false);
	enabled = $state(read(ENABLED) !== '0');
	minutes = $state(Math.max(1, Number(read(MINUTES)) || 5));
	current = $state<Person | null>(null);
	/** Shown briefly right after someone picks their name. */
	greeting = $state<string | null>(null);

	private timer: ReturnType<typeof setTimeout> | null = null;
	private greetTimer: ReturnType<typeof setTimeout> | null = null;
	private listening = false;

	/** The picker shows on the dashboard when it's on, people exist and nobody is picked. */
	get picking() {
		return this.enabled && this.loaded && this.list.length > 0 && this.current === null;
	}

	async load() {
		try {
			const r = await get<{ people: Person[] }>('/presence');
			this.list = r.people ?? [];
		} catch {
			this.list = [];
		}
		const saved = read(CURRENT);
		this.current = this.list.find((p) => p.id === saved) ?? null;
		this.loaded = true;
		if (this.current) this.arm();
		this.listen();
	}

	pick(p: Person) {
		this.current = p;
		write(CURRENT, p.id);
		this.greeting = `${hello()}, ${p.name}`;
		if (this.greetTimer) clearTimeout(this.greetTimer);
		this.greetTimer = setTimeout(() => (this.greeting = null), 1800);
		this.arm();
	}

	/** Back to the picker. */
	reset() {
		this.current = null;
		this.greeting = null;
		write(CURRENT, null);
		if (this.timer) clearTimeout(this.timer);
		this.timer = null;
	}

	setEnabled(on: boolean) {
		this.enabled = on;
		write(ENABLED, on ? '1' : '0');
		if (!on) this.reset();
	}

	setMinutes(m: number) {
		this.minutes = Math.min(240, Math.max(1, Math.round(m) || 5));
		write(MINUTES, String(this.minutes));
		this.arm();
	}

	/** Restart the countdown; called on every touch, click, key or scroll. */
	private arm() {
		if (this.timer) clearTimeout(this.timer);
		this.timer = null;
		if (!this.enabled || !this.current) return;
		this.timer = setTimeout(() => this.reset(), this.minutes * 60_000);
	}

	private listen() {
		if (this.listening || typeof window === 'undefined') return;
		this.listening = true;
		const poke = () => this.current && this.arm();
		for (const ev of ['pointerdown', 'keydown', 'wheel', 'touchstart']) window.addEventListener(ev, poke, { passive: true });
	}
}

export const people = new People();
