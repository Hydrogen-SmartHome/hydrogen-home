<script lang="ts">
	import { onDestroy } from 'svelte';
	import Icon from './Icon.svelte';

	let { ids, names, reorder, remove }: {
		ids: string[];
		names: Record<string, string>;
		reorder: (ids: string[]) => void;
		remove: (id: string) => void;
	} = $props();

	let list: HTMLUListElement;
	let drag = $state<{ pointer: number; from: number; to: number; offset: number; y: number; height: number } | null>(null);
	let frame = 0;
	let announcement = $state('');

	function move(from: number, to: number) {
		if (from === to || to < 0 || to >= ids.length) return;
		const next = [...ids];
		const [item] = next.splice(from, 1);
		next.splice(to, 0, item);
		reorder(next);
		announcement = names[item] + ' moved to position ' + (to + 1) + ' of ' + next.length;
	}

	function position() {
		if (!drag) return;
		const row = list.children[drag.from].getBoundingClientRect();
		const top = drag.y - drag.offset;
		const bounds = list.getBoundingClientRect();
		const y = Math.max(bounds.top, Math.min(top, bounds.bottom - drag.height));
		let to = drag.from;
		for (let i = 0; i < list.children.length; i++) {
			const rect = list.children[i].getBoundingClientRect();
			const center = rect.top + rect.height / 2;
			if (i < drag.from && y < center) to = Math.min(to, i);
			if (i > drag.from && y + drag.height > center) to = i;
		}
		drag.to = to;
		list.style.setProperty('--shift', (y - row.top) + 'px');
	}

	function start(event: PointerEvent, from: number) {
		if (event.button !== 0 || !event.isPrimary || drag) return;
		const handle = event.currentTarget as HTMLButtonElement;
		handle.setPointerCapture(event.pointerId);
		const row = list.children[from].getBoundingClientRect();
		drag = { pointer: event.pointerId, from, to: from, offset: event.clientY-row.top, y: event.clientY, height: row.height };
		list.style.setProperty('--shift', '0px');
		const scroller = list.closest('dialog')?.firstElementChild;
		function scroll() {
			if (!drag || !scroller) return;
			const rect = scroller.getBoundingClientRect();
			const delta = drag.y < rect.top + 105 ? -8 : drag.y > rect.bottom - 100 ? 8 : 0;
			if (delta) {
				scroller.scrollTop += delta;
				position();
			}
			frame = requestAnimationFrame(scroll);
		}
		frame = requestAnimationFrame(scroll);
	}

	function finish(commit: boolean) {
		cancelAnimationFrame(frame);
		const current = drag;
		drag = null;
		if (commit && current) move(current.from, current.to);
	}
	onDestroy(() => finish(false));
</script>

<ul bind:this={list} class="rounded-2xl bg-surface-2" class:dragging={!!drag}>
	{#each ids as id, i (id)}
		{@const label = names[id]}
		{@const active = drag?.from === i}
		{@const shift = drag && i > drag.from && i <= drag.to ? -drag.height :
			drag && i < drag.from && i >= drag.to ? drag.height : 0}
		<li class="relative" class:active>
			<div class="row flex min-h-14 items-center gap-1 px-1" style:transform={active ? 'translateY(var(--shift))' : 'translateY('+shift+'px)'}>
				<button class="grid size-11 shrink-0 cursor-grab touch-none place-items-center text-muted active:cursor-grabbing"
					aria-label={'Drag ' + label} title="Drag or use the up and down arrow keys"
					onpointerdown={e => start(e, i)}
					onpointermove={e => { if (drag?.pointer === e.pointerId) { drag.y = e.clientY; position(); } }}
					onpointerup={e => { if (drag?.pointer === e.pointerId) { drag.y = e.clientY; position(); finish(true); } }}
					onlostpointercapture={e => { if (drag?.pointer === e.pointerId) finish(false); }}
					onkeydown={e => {
						if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
							e.preventDefault();
							move(i, i + (e.key === 'ArrowUp' ? -1 : 1));
						}
					}}>
					<Icon name="grip" size={20}/>
				</button>
				<span class="min-w-0 flex-1 text-sm font-medium [overflow-wrap:anywhere]">{label}</span>
				<button class="grid size-11 shrink-0 place-items-center text-alert" aria-label={'Remove '+label} onclick={() => remove(id)}>
					<Icon name="trash" size={18}/>
				</button>
			</div>
		</li>
	{/each}
</ul>
<span class="sr-only" aria-live="polite">{announcement}</span>

<style>
	.dragging {user-select:none}
	.active {z-index:2}
	.active .row {background:var(--color-surface);border-radius:16px;box-shadow:0 6px 24px #0002;outline:2px solid var(--color-accent)}
	@media (prefers-reduced-motion:no-preference) {
		.dragging li:not(.active) .row {transition:transform 150ms ease}
	}
</style>
