// Opt-in location sharing. Two switches must both be on: the person's consent on the
// server, and this device ("share from this phone"). Browsers only provide a position
// while Hydrogen is open, so this is best effort: reports go stale when it's closed.
import { post } from './api';

const KEY = 'h2.shareLocation';
const MIN_INTERVAL = 60_000;
const MIN_MOVE_M = 50;

function metres(a: GeolocationCoordinates, b: GeolocationCoordinates) {
	const r = (d: number) => (d * Math.PI) / 180;
	const h = Math.sin(r(b.latitude - a.latitude) / 2) ** 2 + Math.cos(r(a.latitude)) * Math.cos(r(b.latitude)) * Math.sin(r(b.longitude - a.longitude) / 2) ** 2;
	return 2 * 6_371_000 * Math.asin(Math.sqrt(h));
}

class LocationShare {
	device = $state(typeof localStorage !== 'undefined' && localStorage.getItem(KEY) === '1');
	place = $state<string | null>(null);
	lastSent = $state(0);
	error = $state('');
	private watch: number | null = null;
	private last: GeolocationCoordinates | null = null;

	get supported() {
		return typeof navigator !== 'undefined' && 'geolocation' in navigator;
	}

	/** Start watching if this device opted in. Safe to call repeatedly. */
	start() {
		if (!this.device || !this.supported || this.watch !== null) return;
		this.watch = navigator.geolocation.watchPosition(
			(p) => this.send(p.coords),
			(e) => (this.error = e.code === e.PERMISSION_DENIED ? 'Location permission was denied in the browser.' : e.message),
			{ enableHighAccuracy: false, maximumAge: 60_000, timeout: 30_000 }
		);
	}

	stop() {
		if (this.watch !== null) navigator.geolocation.clearWatch(this.watch);
		this.watch = null;
	}

	setDevice(on: boolean) {
		this.device = on;
		localStorage.setItem(KEY, on ? '1' : '0');
		this.error = '';
		if (on) this.start();
		else this.stop();
	}

	private async send(c: GeolocationCoordinates) {
		const now = Date.now();
		if (this.last && now - this.lastSent < MIN_INTERVAL && metres(this.last, c) < MIN_MOVE_M) return;
		try {
			const r = await post<{ place: string }>('/presence/location', { latitude: c.latitude, longitude: c.longitude, accuracy: c.accuracy });
			this.place = r.place;
			this.last = c;
			this.lastSent = now;
			this.error = '';
		} catch {
			// Not linked or consent withdrawn: stop asking the browser.
			this.stop();
		}
	}
}

export const location = new LocationShare();
