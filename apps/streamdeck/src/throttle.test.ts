import assert from "node:assert/strict";
import { test } from "node:test";
import { throttle } from "./throttle.ts";

test("runs now, then collapses a burst into one trailing run", async () => {
	let runs = 0;
	const t = throttle(() => runs++, 40);
	t.run();
	t.run();
	t.run();
	assert.equal(runs, 1);
	await new Promise((resolve) => setTimeout(resolve, 80));
	assert.equal(runs, 2);
});

test("cancel drops the pending run", async () => {
	let runs = 0;
	const t = throttle(() => runs++, 40);
	t.run();
	t.run();
	t.cancel();
	await new Promise((resolve) => setTimeout(resolve, 80));
	assert.equal(runs, 1);
});
