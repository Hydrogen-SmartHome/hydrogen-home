export type Kind =
	| 'light'
	| 'switch'
	| 'sensor'
	| 'binary_sensor'
	| 'climate'
	| 'cover'
	| 'lock'
	| 'media_player'
	| 'camera';

export interface User {
	id: number;
	username: string;
	display_name: string;
	is_admin: boolean;
}

export interface Floor {
	id: string;
	name: string;
	level: number;
	icon: string | null;
}

export interface Area {
	id: string;
	name: string;
	floor_id: string | null;
	icon: string | null;
	sort: number;
}

export interface Device {
	id: string;
	integration: string;
	unique_id: string;
	name: string;
	manufacturer: string | null;
	model: string | null;
	sw_version: string | null;
	area_id: string | null;
	created_at: number;
}

export interface Entity {
	id: string;
	integration: string;
	unique_id: string;
	device_id: string | null;
	area_id: string | null;
	/** Effective area: own, else the device's. */
	area: string | null;
	kind: Kind;
	name: string;
	icon: string | null;
	device_class: string | null;
	unit: string | null;
	capabilities: Record<string, any>;
	hidden: boolean;
	created_at: number;
}

export type Attrs = Record<string, any>;

/** Wire state: value, attributes, last changed, last updated. */
export interface EntityState {
	v: any;
	a: Attrs;
	c: number;
	u: number;
}

export interface Location {
	name: string;
	latitude: number;
	longitude: number;
	elevation?: number;
	timezone?: string | null;
	unit_system: 'metric' | 'imperial';
}

export interface Bootstrap {
	user: User;
	config: { location: Location | null; onboarded: boolean; sigenergy?: boolean; version: string };
	floors: Floor[];
	areas: Area[];
	devices: Device[];
	entities: Entity[];
	states: Record<string, EntityState>;
	services: Record<string, string[]>;
}
