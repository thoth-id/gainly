// Runs at most once per interval; calls in between collapse into one trailing run.
export function throttle(fn: () => void, intervalMs: number): { run: () => void; cancel: () => void } {
	let last = 0;
	let timer: ReturnType<typeof setTimeout> | undefined;

	const fire = (): void => {
		timer = undefined;
		last = Date.now();
		fn();
	};

	return {
		run(): void {
			if (timer) return;
			const wait = last + intervalMs - Date.now();
			if (wait <= 0) fire();
			else timer = setTimeout(fire, wait);
		},
		cancel(): void {
			if (timer) clearTimeout(timer);
			timer = undefined;
		},
	};
}
