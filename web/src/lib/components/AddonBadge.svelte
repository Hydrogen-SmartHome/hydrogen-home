<script lang="ts">
	import { brandIcon } from '$lib/brands';
	import Icon from './Icon.svelte';
	import type { IconName } from '$lib/icons';

	let { id }: { id: string } = $props();
	const styles = new Map<string, [string, IconName]>([
		['jellyfin', ['#7244ce', 'jellyfin']],
		['audiobookshelf', ['#a95329', 'audiobookshelf']],
		['bambulab', ['#158443', 'bambulab']],
		['homekit', ['#eb8100', 'home']],
		['homeassistant', ['#087fba', 'home']],
		['uptime', ['#5266c7', 'history']]
	]);
	const style = $derived(styles.get(id));
</script>

<span aria-hidden="true" class="grid size-9 shrink-0 place-items-center rounded-[10px] text-white" style:background={style?.[0] ?? '#74747c'}>
	<Icon name={style?.[1] ?? brandIcon(id) ?? 'plug'} size={21} />
</span>
