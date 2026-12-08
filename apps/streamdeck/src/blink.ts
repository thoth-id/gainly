import { core } from "./core.ts";

const BLINK_MS = 500;

// Half-second clock for keys that blink while the core hears speech nobody hears. It runs only
// while talk.mutedSpeech is true.
class Blink {
	phase = false;
	private timer: ReturnType<typeof setInterval> | undefined;
	private listeners = new Set<() => void>();

	constructor() {
		core.on("state", () => this.sync());
	}

	subscribe(listener: () => void): void {
		this.listeners.add(listener);
	}

	private sync(): void {
		const speech = core.state?.talk.mutedSpeech === true;
		if (speech && !this.timer) {
			this.phase = true;
			this.timer = setInterval(() => {
				this.phase = !this.phase;
				for (const listener of this.listeners) listener();
			}, BLINK_MS);
		} else if (!speech && this.timer) {
			clearInterval(this.timer);
			this.timer = undefined;
			this.phase = false;
		}
	}
}

export const blink = new Blink();
