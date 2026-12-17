<script lang="ts">
	import type { Design } from '$lib/house';
	let { design }: { design: Design } = $props();
	const c = $derived(design.colors);
	const f = $derived(design.features);
</script>

<svg viewBox="0 0 640 640" role="img" aria-label="Custom house" style="width:100%;display:block">
	<path fill="#19222e" d="M27 380L292 277 613 399V414L350 526 27 395Z"/>
	<path fill="#668671" d="M27 380L292 277 613 399 350 511Z"/>
	<path fill="#9198a1" d="M252 472L465 343 613 399 350 511Z"/>
	<path fill={c[0]} d="M100 385V263L183 169 276 336V456Z"/>
	<path fill={c[0]} d="M276 456V323L461 246V379Z"/>
	<path fill="#0003" d="M276 456V323L461 246V379Z"/>
	<path fill={c[1]} stroke={c[2]} stroke-width="6" stroke-linejoin="round" d="M87 271L181 155 370 86 477 250 280 333 181 169Z"/>
	{#if f[0]}
		<g transform="matrix(1 -.386 .64 1 211 169)" stroke="#97adc1" stroke-width="1.5">
			<rect width="159" height="132" fill="#192d49" rx="3"/>
			{#each [1,2,3,4,5] as i}
				<path d={'M'+i*26.5+' 0v132 M0 '+i*22+'h159'}/>
			{/each}
		</g>
	{/if}
	<g transform="matrix(1 .4 0 1 100 261)" fill={f[4]?'#ffcf88':'#344555'} stroke={c[2]} stroke-width="5">
		{#each [[21,46],[110,46],[48,-35],[96,-35]] as pos}
			<rect x={pos[0]} y={pos[1]} width="33" height="40"/>
			<path stroke-width="2" d={'M'+(pos[0]+16)+' '+pos[1]+'v40'}/>
		{/each}
	</g>
	<g transform="matrix(1 -.416 0 1 276 456)">
		<rect x="18" y="-89" width="36" height="89" fill={c[3]} stroke={c[2]} stroke-width="4"/>
		<circle cx="45" cy="-41" r="3" fill="white"/>
		<rect x="106" y="-94" width="53" height="46" fill={f[4]?'#ffcf88':'#344555'} stroke={c[2]} stroke-width="5"/>
	</g>
	{#if f[1]}
		<path stroke={c[2]} stroke-width="6" d="M405 304V413 M566 323V399 M484 354V438"/>
		<path fill={c[1]} stroke={c[2]} stroke-width="4" d="M376 297L458 263 578 311 491 347Z"/>
	{/if}
	<path fill="#dbe1ec" d="M329 384L350 375 374 384V435L351 446 329 437Z"/>
	<path fill="#fff" d="M329 384L351 393V446L329 437Z"/>
	<path stroke="#129d8e" stroke-width="4" d="M339 386L350 390"/>
	{#each [0,1] as i}
		{#if f[2+i]}
			<g transform={'translate('+(411-i*69)+' '+(402+i*35)+') scale(.83)'}>
				<ellipse cx="46" cy="27" rx="84" ry="24" fill="#1115"/>
				<path fill={c[4+i]} stroke="#101720" stroke-width="2" d="M-36 8L-5 -6 15 -38 70 -58 117 -41 126 -7 18 42 -36 23Z"/>
				<path fill="#192635" stroke="#bbc5d5" stroke-width="2" d="M-2 -7L16 -34 59 -18 44 9Z M51 7L65 -18 111 -36 113 -17Z"/>
				<path stroke="#fff" stroke-width="4" d="M-32 12l12 5 M0 23l12 4"/>
				{#each [36,102] as x}
					<ellipse cx={x} cy={48-x*.44} rx="10" ry="13" fill="#b9c1cb" stroke="#191d26" stroke-width="6"/>
				{/each}
			</g>
		{/if}
	{/each}
	{#each [0,1,2,3] as i}
		<circle cx={83+i*43} cy={372+i*17} r={i===2?27:18} fill={i%2?'#325946':'#497657'}/>
	{/each}
</svg>
