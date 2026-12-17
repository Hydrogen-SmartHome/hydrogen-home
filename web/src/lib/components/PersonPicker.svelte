<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { people, type Person } from '$lib/people.svelte';

	// A stable, pleasant colour per person, like Apple's contact avatars.
	const TINTS = [
		['#ff9f0a', '#ff6b3d'],
		['#30b0c7', '#0a84ff'],
		['#bf5af2', '#7d5cf7'],
		['#34c759', '#1f9e74'],
		['#ff375f', '#e0307a'],
		['#64d2ff', '#4a8cff'],
		['#ffd60a', '#ff9f0a'],
		['#ac8e68', '#8e6b45']
	];
	function tint(id: string) {
		let h = 0;
		for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
		const [a, b] = TINTS[h % TINTS.length];
		return `background: linear-gradient(160deg, ${a}, ${b})`;
	}
	const initials = (name: string) =>
		name
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0].toUpperCase())
			.join('');
	const where = (p: Person) => (p.state === 'home' ? 'Home' : p.state === 'away' ? 'Away' : p.state ? p.state.replace(/_/g, ' ') : '');

	function choose(p: Person) {
		people.pick(p);
		if (page.url.pathname !== '/') goto('/');
	}
</script>

{#if people.picking}
	<div class="picker wallpaper fixed inset-0 z-[60] flex flex-col items-center justify-center overflow-y-auto px-6 py-12" role="dialog" aria-modal="true" aria-labelledby="picker-title">
		<h2 id="picker-title" class="text-center text-[34px] leading-[41px] font-bold tracking-tight">Who’s here?</h2>
		<ul class="mt-10 flex max-w-3xl flex-wrap justify-center gap-x-8 gap-y-9 sm:gap-x-12">
			{#each people.list as p, i (p.id)}
				<li class="rise" style="animation-delay: {i * 60}ms">
					<button class="group flex w-28 flex-col items-center gap-3 rounded-3xl text-center sm:w-36" onclick={() => choose(p)}>
						<span
							class="grid size-24 place-items-center rounded-full text-[34px] font-semibold text-white shadow-[0_10px_30px_rgb(0_0_0/0.18)] transition duration-300 ease-out group-hover:scale-105 group-active:scale-95 sm:size-32 sm:text-[44px]"
							style={tint(p.id)}
							aria-hidden="true">{initials(p.name)}</span
						>
						<span class="leading-tight">
							<span class="block text-[17px] font-semibold">{p.name}</span>
							{#if where(p)}
								<span class="mt-0.5 flex items-center justify-center gap-1.5 text-[13px] text-muted capitalize">
									<span class="size-1.5 rounded-full {p.state === 'home' ? 'bg-switch' : 'bg-faint'}"></span>{where(p)}
								</span>
							{/if}
						</span>
					</button>
				</li>
			{/each}
		</ul>
	</div>
{/if}

{#if people.greeting}
	<div class="greet pointer-events-none fixed inset-0 z-[60] grid place-items-center px-6" role="status">
		<p class="text-center text-[44px] leading-tight font-bold tracking-tight sm:text-[64px]">{people.greeting}</p>
	</div>
{/if}

<style>
	.picker {
		animation: fade 300ms ease-out;
	}
	.rise {
		animation: rise 450ms cubic-bezier(0.32, 0.72, 0, 1) both;
	}
	.greet {
		background: var(--wallpaper);
		animation: greet 1800ms cubic-bezier(0.32, 0.72, 0, 1) forwards;
	}
	.greet p {
		animation: pop 1800ms cubic-bezier(0.32, 0.72, 0, 1) forwards;
	}
	@keyframes fade {
		from {
			opacity: 0;
		}
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(16px) scale(0.96);
		}
	}
	@keyframes greet {
		0%,
		65% {
			opacity: 1;
		}
		100% {
			opacity: 0;
		}
	}
	@keyframes pop {
		0% {
			opacity: 0;
			transform: scale(0.92);
		}
		25%,
		70% {
			opacity: 1;
			transform: none;
		}
		100% {
			opacity: 0;
			transform: scale(1.04);
		}
	}
</style>
