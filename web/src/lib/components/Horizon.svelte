<div aria-hidden="true">
	<svg viewBox="0 0 760 240" preserveAspectRatio="xMaxYMid slice">
		<defs>
			<radialGradient id="halo">
				<stop stop-color="#fffaca" stop-opacity=".85"/>
				<stop offset="1" stop-color="#ffab70" stop-opacity="0"/>
			</radialGradient>
			<path id="fir" d="M0 0l-4 16 2-1-5 12 4-2-7 14 6-3-9 16 11-2v7h4v-7l10 2-8-16 6 3-7-14 4 2-5-12 2 1z"/>
		</defs>
		<circle cx="612" cy="82" r="172" fill="url(#halo)"/>
		<circle cx="612" cy="82" r="34" fill="#fffada"/>
		<path fill="#dc8d85" d="M0 172L300 118 355 128 392 111 425 116 476 88 501 99 511 97 569 129 640 114 675 94 699 102 760 69V240H0Z"/>
		<path fill="#ac7486" d="M0 213L280 164 331 148 399 163 461 145 516 154 562 134 601 129 628 117 654 126 708 96 760 108V240H0Z"/>
		<path fill="#725e81" d="M0 135Q224 104 352 139T530 177Q590 178 645 150T760 127V240H0Z"/>
		<path fill="#484665" d="M0 240Q262 154 397 183T620 187L760 130V240Z"/>
		<g fill="#292e4b">
			<path d="M340 240Q587 222 760 159V240Z"/>
			{#each Array(84) as _, i}
				<use href="#fir" transform="translate({430+i*4} {244-i*.80+9*Math.sin(i*.05)}) scale({(0.18+(i%7)*.05+i*.008)*(1+.5*Math.sin(i*31))}) translate(0 -54)"/>
			{/each}
		</g>
	</svg>
</div>

<style>
	div { position:absolute; inset:0; z-index:-1; background:linear-gradient(165deg,#ffe4c7,#ffb294); }
	svg { position:absolute; right:0; height:100%; width:min(100%, 54rem); background:linear-gradient(#acb8ed,#ffb29c 51%,#ffdaaf); mask-image:linear-gradient(90deg, transparent, black 62%); }
	:global([data-theme=dark]) div { background:#20213b; }
	:global([data-theme=dark]) svg { filter:grayscale(1) brightness(.47) sepia(.6) hue-rotate(185deg) saturate(2); }
	@media (prefers-color-scheme:dark) {
		:global(:root:not([data-theme=light])) div { background:#20213b; }
		:global(:root:not([data-theme=light])) svg { filter:grayscale(1) brightness(.47) sepia(.6) hue-rotate(185deg) saturate(2); }
	}
	@media(max-width:640px) {
		svg { width:100%; mask-image:linear-gradient(90deg, transparent 15%,black 105%); }
	}
</style>
