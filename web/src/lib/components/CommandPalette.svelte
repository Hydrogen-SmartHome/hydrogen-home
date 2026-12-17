<script lang="ts">
	import { goto } from '$app/navigation';
	import { hub } from '$lib/hub.svelte';
	import { ui, openControls, setTheme, getTheme } from '$lib/ui.svelte';
	import { areaIcon, entityIcon, isActive, stateLabel, toggleable } from '$lib/format';
	import LocalSpeech from './LocalSpeech.svelte';
	import { localCommand, locales, type Language } from '$lib/localCommands';
	import { toast } from '$lib/toast.svelte';
	import { fuzzy } from '$lib/fuzzy';
	import type { IconName } from '$lib/icons';
	import Icon from './Icon.svelte';

	interface Item {
		id: string;
		icon: IconName;
		title: string;
		detail: string;
		hint?: string;
		run: () => void;
		keywords?: string;
	}

	let dialog: HTMLDialogElement;
	let input = $state<HTMLInputElement>();
	let query = $state('');
	let active = $state(0);
	function preferredLanguage(): Language {
		if (typeof navigator === 'undefined') return 'en';
		try {
			const stored = localStorage.getItem('h2.commandLanguage');
			if (stored === 'de' || stored === 'en') return stored;
		} catch { /* Browser storage is optional. */ }
		return navigator.language.startsWith('de') ? 'de' : 'en';
	}
	let language = $state<Language>(preferredLanguage());
	const de = $derived(language === 'de');
	let spoken = $state(false);
	const command = $derived(localCommand(query, Object.values(hub.entities), hub.areas, language));

	function reply(text: string) {
		toast(text);
		if (!spoken || !window.speechSynthesis) return;
		const voice = speechSynthesis.getVoices().find(v => v.localService && v.lang.toLowerCase().startsWith(language));
		if (!voice) return;
		const message = new SpeechSynthesisUtterance(text);
		message.voice = voice;
		message.lang = voice.lang;
		speechSynthesis.speak(message);
	}

	$effect(() => {
		if (ui.palette && !dialog.open) {
			query = '';
			active = 0;
			dialog.showModal();
			queueMicrotask(() => input?.focus());
		} else if (!ui.palette && dialog.open) dialog.close();
	});

	const close = () => (ui.palette = false);

	const items = $derived.by<Item[]>(() => {
		const areaName = (id: string | null) => hub.areas.find((a) => a.id === id)?.name ?? (de ? 'Kein Raum' : 'No room');
		const out: Item[] = [];
		for (const e of Object.values(hub.entities)) {
			if (e.hidden) continue;
			const s = hub.states[e.id];
			const can = toggleable(e) && s?.v !== 'unavailable';
			const on = isActive(e, s);
			out.push({
				id: e.id,
				icon: hub.deviceBrand(e) ?? entityIcon(e, s),
				title: e.name,
				detail: `${areaName(e.area)} · ${stateLabel(e, s)}`,
				hint: de ? (can ? (on ? 'Ausschalten' : 'Einschalten') : 'Öffnen') : can ? (on ? 'Turn off' : 'Turn on') : 'Open',
				keywords: `${areaName(e.area)} ${e.kind.replace('_', ' ')} ${e.device_class ?? ''}`,
				run: () => {
					if (can) hub.call(e.kind, on ? 'turn_off' : 'turn_on', e.id, {}, { v: on ? 'off' : 'on' });
					else openControls(e);
				}
			});
		}
		for (const a of hub.areas) {
			out.push({ id: `area:${a.id}`, icon: areaIcon(a.name, a.icon), title: a.name, detail: de ? 'Raum' : 'Room', hint: de ? 'Öffnen' : 'Go', run: () => goto(`/room/${a.id}`) });
		}
		const lightsOn = Object.values(hub.entities).filter((e) => e.kind === 'light' && hub.states[e.id]?.v === 'on').map((e) => e.id);
		if (lightsOn.length) {
			out.push({ id: 'act:lights-off', icon: 'moon', title: de ? 'Alle Lichter ausschalten' : 'Turn off all lights', detail: `${lightsOn.length} ${de ? "an" : "on"}`, hint: de ? 'Ausführen' : 'Run', keywords: 'everything night', run: () => hub.call('light', 'turn_off', lightsOn, {}, { v: 'off' }) });
		}
		out.push(
			{ id: 'nav:home', icon: 'home', title: de ? 'Zuhause' : 'Home', detail: de ? 'Alle Räume' : 'All rooms', hint: de ? 'Öffnen' : 'Go', run: () => goto('/') },
			{ id: 'nav:automations', icon: 'bot', title: de ? 'Automationen' : 'Automations', detail: de ? 'Seite' : 'Page', hint: de ? 'Öffnen' : 'Go', run: () => goto('/automations') },
			{ id: 'nav:settings', icon: 'settings', title: de ? 'Einstellungen' : 'Settings', detail: de ? 'Räume, Geräte, Konto' : 'Rooms, devices, account', hint: de ? 'Öffnen' : 'Go', run: () => goto('/settings') },
			{ id: 'act:theme', icon: 'moon', title: de ? 'Design wechseln' : 'Switch theme', detail: de ? ({ dark: 'Dunkel', light: 'Hell', system: 'System' })[getTheme()] : getTheme(), hint: de ? 'Ausführen' : 'Run', keywords: 'dark light mode appearance', run: () => setTheme(getTheme() === 'dark' ? 'light' : getTheme() === 'light' ? 'system' : 'dark') }
		);
		return out;
	});

	const results = $derived.by<Item[]>(() => {
		const request = command;
		if (typeof request === 'string') return [];
		if (request) {
			const { targets, title, service, data } = request;
			const detail = targets.map(e => {
				const room = hub.areas.find(a => a.id === e.area)?.name;
				return [room, e.name].filter(Boolean).join(' · ');
			}).join(', ');
			return [{
				id: 'local-command', icon: entityIcon(targets[0]), title, detail, hint: de ? 'Ausführen' : 'Run',
				run: async () => {
					if (await hub.call(targets[0].kind, service, targets.map(e => e.id), data)) reply(title + (de ? ' — erledigt' : ' — done'));
				}
			}];
		}
		if (!query.trim()) {
			// Without a query: things that are on first, then rooms.
			return items.filter((i) => i.id.startsWith('act:') || i.id.startsWith('area:') || (hub.entities[i.id] && isActive(hub.entities[i.id], hub.states[i.id]))).slice(0, 12);
		}
		return items
			.map((i) => ({ i, s: Math.max(fuzzy(query, i.title), fuzzy(query, `${i.title} ${i.keywords ?? ''}`) - 50) }))
			.filter((x) => x.s >= 0)
			.sort((a, b) => b.s - a.s || a.i.title.length - b.i.title.length)
			.slice(0, 12)
			.map((x) => x.i);
	});

	function key(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') active = (active + 1) % Math.max(1, results.length);
		else if (e.key === 'ArrowUp') active = (active - 1 + results.length) % Math.max(1, results.length);
		else if (e.key === 'Enter') {
			const r = results[active];
			if (r) {
				close();
				r.run();
			}
		} else return;
		e.preventDefault();
	}
</script>

<dialog
	bind:this={dialog}
	onclose={close}
	onclick={(e) => e.target === dialog && close()}
	aria-label="Command palette"
	class="mx-auto mt-[12vh] w-[calc(100%-1.5rem)] max-w-xl overflow-hidden rounded-[22px] border border-line/60 chrome p-0 text-ink shadow-pop backdrop:bg-black/25 backdrop:backdrop-blur-sm"
>
	<div class="flex items-center gap-3 border-b border-line px-4">
		<Icon name="search" class="text-muted" />
		<input
			bind:this={input}
			bind:value={query}
			oninput={() => (active = 0)}
			onkeydown={key}
			placeholder={de ? 'Suchen oder Befehl eingeben' : 'Search or type a command'}
			class="h-14 min-w-0 w-full bg-transparent text-[20px] outline-none placeholder:text-faint"
			role="combobox"
			aria-expanded="true"
			aria-controls="palette-list"
			aria-activedescendant={results[active] ? `pal-${results[active].id}` : undefined}
			aria-autocomplete="list"
		/>
		{#if ui.palette}
			{#key language}<LocalSpeech {language} transcript={text => { query = text; active = 0; input?.focus(); }} />{/key}
		{/if}
		<kbd class="hidden rounded-md border border-line px-1.5 py-0.5 text-xs text-muted sm:block">esc</kbd>
	</div>
	<div class="flex flex-wrap justify-between gap-2 px-4 pt-3 text-xs text-muted">
		<div role="group" aria-label={de ? 'Befehlssprache' : 'Command language'} class="flex rounded-lg bg-surface-2 p-0.5">
			{#each ['en', 'de'] as const as code}
				<button class="rounded-md px-2 py-1 aria-pressed:bg-surface aria-pressed:text-ink"
					lang={code} aria-pressed={language === code} onclick={() => {
						language = code;
						try { localStorage.setItem('h2.commandLanguage', language); } catch { /* Session only. */ }
						input?.focus();
					}}>{code === 'de' ? 'Deutsch' : 'English'}</button>
			{/each}
		</div>
		<span>{de ? 'Beispiel „Schalte das Licht in der Küche aus“' : 'Try “Turn off the kitchen lights”'}</span>
		<label><input type="checkbox" bind:checked={spoken} /> {de ? 'Antworten lokal vorlesen' : 'Speak replies locally'}</label>
	</div>
	<ul id="palette-list" role="listbox" aria-label="Results" class="max-h-[50vh] overflow-y-auto p-2">
		{#each results as r, i (r.id)}
			<li
				id="pal-{r.id}"
				role="option"
				aria-selected={i === active}
				class="flex cursor-pointer items-center gap-3 rounded-[12px] px-3 py-2 {i === active ? 'bg-accent text-accent-ink' : ''}"
				onpointermove={() => (active = i)}
				onclick={() => {
					close();
					r.run();
				}}
				onkeydown={() => {}}
			>
				<span class="grid size-9 place-items-center rounded-[10px] {i === active ? 'bg-white/20' : 'bg-surface-2 text-muted'}"><Icon name={r.icon} size={18} /></span>
				<span class="min-w-0 flex-1">
					<span class="block truncate font-medium">{r.title}</span>
					<span class="block truncate text-[13px] {i === active ? 'text-accent-ink/85' : 'text-muted'}">{r.detail}</span>
				</span>
				{#if i === active && r.hint}<span class="text-xs font-medium text-accent-ink/85">{r.hint} ↵</span>{/if}
			</li>
		{:else}
			<li class="px-3 py-8 text-center text-sm text-muted">{typeof command === 'string' ? command : de ? 'Keine Treffer für „' + query + '“' : 'Nothing matches “' + query + '”'}</li>
		{/each}
	</ul>
</dialog>
