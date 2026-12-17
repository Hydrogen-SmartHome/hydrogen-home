export type Design = {
	mode: 'original' | 'builder' | 'photo';
	colors: string[];
	features: boolean[];
	image: string;
	paths: string[];
};
export type Installed = { credit: string; paths: string[] };
export const originalPaths = [
	'M750 475 L750 607 Q750 648 698 660 L510 713',
	'M510 756 L631 866', 'M481 787 L481 825',
	'M665 921 V1030 Q665 1070 710 1085 L1010 1180',
	'M704 877 H795 Q840 877 840 823 V728 Q840 692 892 680 L1010 630',
	'M444 747 H326 Q296 747 273 728 L130 688'
];
export const builderPaths = [
	'M600 475 L699 549 V774', 'M699 774 L552 835', 'M699 774 V874',
	'M699 774 L823 826 V950 L1000 877', 'M552 835 L465 799', 'M699 774 L760 800 V893'
];
export function defaults(mode: Design['mode'], installed: Installed | null): Design {
	return {
		mode, image: '',
		colors: ['#c66750','#39475e','#f2e9db','#32617c','#306fb6','#242934'],
		features: [true,true,true,true,true],
		paths: mode === 'photo' ? Array(6).fill('') : [...(mode === 'builder' ? builderPaths : installed?.paths ?? originalPaths)]
	};
}
