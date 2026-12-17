<script lang="ts">
	import { onDestroy } from 'svelte';
	let error = $state('');

	import { locales, type Language } from '$lib/localCommands';
	let { language, transcript }: { language: Language; transcript: (text: string) => void } = $props();
	type Recognizer = {
		processLocally: boolean;
		lang: string;
		start(): void;
		abort(): void;
		onresult: (event: { results: { transcript: string }[][] }) => void;
		onerror: () => void;
		onend: () => void;
	};
	type Speech = {
		new(): Recognizer;
		available?: (options: { langs: string[]; processLocally: boolean }) => Promise<string>;
	};
	let listening = $state(false);
	let recognition: Recognizer | undefined;
	let closed = false;
	onDestroy(() => {
		closed = true;
		recognition?.abort();
	});

	async function listen() {
		if (listening) {
			recognition?.abort();
			listening = false;
			return;
		}
		error = '';
		const browser = window as Window & { SpeechRecognition?: Speech; webkitSpeechRecognition?: Speech };
		const Engine = browser.SpeechRecognition ?? browser.webkitSpeechRecognition;
		try {
			if (!Engine?.available || !('processLocally' in Engine.prototype)) throw new Error();
			listening = true;
			if (await Engine.available({ langs: [locales[language]], processLocally: true }) !== 'available') throw new Error();
			if (closed || !listening) return;
			const session = recognition = new Engine();
			session.lang = locales[language];
			session.processLocally = true;
			session.onresult = e => {
				if (!closed && listening) transcript(e.results[0][0].transcript);
			};
			session.onerror = () => {
				if (!closed && listening) error = language === 'de' ? 'Kein Befehl erkannt. Prüfe den Mikrofonzugriff.' : 'Could not hear a command. Check microphone access.';
			};
			session.onend = () => listening = false;
			session.start();
		} catch {
			listening = false;
			if (!closed) error = language === 'de' ? 'Lokale deutsche Spracherkennung nicht verfügbar. Gib den Befehl ein.' : 'On-device English recognition is unavailable. Type your command instead.';
		}
	}
</script>

<button class="min-h-10 shrink-0 text-sm font-medium text-accent" onclick={listen} aria-pressed={listening}>
	{language === 'de' ? (listening ? 'Stopp' : 'Diktieren') : listening ? 'Stop' : 'Dictate'}
</button>
{#if error}
	<button class="absolute inset-x-2 top-1 z-10 rounded-xl bg-surface p-3 text-sm text-ink shadow-card" onclick={() => error = ''}>{error} ×</button>
{/if}
