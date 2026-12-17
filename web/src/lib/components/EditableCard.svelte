<script lang="ts">
	import { onDestroy, type Snippet } from 'svelte';
	import Icon from './Icon.svelte';

	let { id, label, group, editing, move, remove, children, nested = false }: {
		id:string; label:string; group:string; editing:boolean; nested?:boolean;
		move:(from:string,to:string)=>void; remove:()=>void; children:Snippet;
	} = $props();
	let node: HTMLDivElement;
	let drag = $state<{ pointer:number; x:number; y:number; left:number; top:number } | null>(null);
	let target: HTMLElement | undefined;
	let frame = 0;
	function cards() {
		return Array.from(document.querySelectorAll<HTMLElement>('[data-home-group="'+group+'"]'))
			.filter(el => el.offsetHeight > 0);
	}
	function highlight(next?: HTMLElement) {
		if (target === next) return;
		target?.removeAttribute('data-drop');
		target = next;
		if (next) next.dataset.drop = 'true';
	}
	function position() {
		if (!drag) return;
		const {x,y,left,top} = drag;
		const rect = node.getBoundingClientRect();
		node.style.setProperty('--dx', (x-left-rect.left)+'px');
		node.style.setProperty('--dy', (y-top-rect.top)+'px');
		highlight(cards().find(el => {
			const r = el.getBoundingClientRect();
			return el !== node && x >= r.left && x <= r.right && y >= r.top - 18 && y <= r.bottom;
		}));
	}
	function start(e: PointerEvent) {
		if (!e.isPrimary || e.button !== 0 || drag) return;
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		const r = node.getBoundingClientRect();
		drag = {pointer:e.pointerId,x:e.clientX,y:e.clientY,left:e.clientX-r.left,top:e.clientY-r.top};
		position();
		function tick() {
			if (!drag) return;
			const delta = drag.y < 125 ? -10 : drag.y > window.innerHeight-110 ? 10 : 0;
			if (delta) { window.scrollBy(0,delta); position(); }
			frame = requestAnimationFrame(tick);
		}
		frame = requestAnimationFrame(tick);
	}
	function finish(commit=false) {
		cancelAnimationFrame(frame);
		const dest = target?.dataset.homeId;
		highlight();
		drag = null;
		if (commit && dest) move(id,dest);
	}
	function track(e: PointerEvent) {
		if (drag?.pointer !== e.pointerId) return;
		drag.x=e.clientX;
		drag.y=e.clientY;
		position();
		if (e.type==='pointerup') finish(true);
	}
	onDestroy(() => finish());
</script>

<div bind:this={node} class="slot" class:editing class:dragging={!!drag} data-home-group={group} data-home-id={id}>
	<div class="surface">
		{#if editing}
			<div class="tools">
				<button class="grid size-10 cursor-grab touch-none place-items-center active:cursor-grabbing"
					aria-label={'Drag '+label} title="Drag or use arrow keys"
					onpointerdown={start} onpointermove={track} onpointerup={track}
					onlostpointercapture={() => finish()}
					onkeydown={e => {
						if (!['ArrowUp','ArrowDown','ArrowLeft','ArrowRight'].includes(e.key)) return;
						e.preventDefault();
						const all = cards();
						const dest = all[all.indexOf(node)+(['ArrowUp','ArrowLeft'].includes(e.key)?-1:1)]?.dataset.homeId;
						if (dest) move(id,dest);
					}}>
					<Icon name="grip" size={20}/>
				</button>
				<button class="grid size-10 place-items-center text-alert" aria-label={'Remove '+label} onclick={remove}>
					<Icon name="trash" size={17}/>
				</button>
			</div>
		{/if}
		<div class="content" inert={editing && !nested}>{@render children()}</div>
	</div>
</div>

<style>
	.slot,.surface,.content{display:contents}
	.editing {display:block;position:relative;min-width:0;border-radius:20px}
	.editing:not(:has(> .surface > .content > :global(*:not(dialog)))) {display:none}
	.editing > .surface {display:flow-root;position:relative;border-radius:20px;outline:1px dashed var(--color-accent);padding:5px}
	.editing[data-home-group="sections"] {margin:32px 0}
	.editing[data-home-group="sections"] > .surface {padding:20px 10px 6px}
	.editing > .surface > .content {display:flow-root}
	.editing > .surface > .content[inert] {pointer-events:none;user-select:none}
	.tools {position:absolute;display:flex;right:9px;top:-18px;border-radius:24px;z-index:3;background:var(--color-surface);color:var(--color-accent);box-shadow:0 2px 12px #0002}
	.dragging {z-index:12;background:var(--color-accent-soft)}
	.dragging > .surface {transform:translate(var(--dx),var(--dy));background:var(--color-surface);opacity:.88;box-shadow:0 12px 40px #0003;pointer-events:none}
	.slot:global([data-drop]) {outline:3px solid var(--color-accent);background:var(--color-accent-soft)}
</style>
