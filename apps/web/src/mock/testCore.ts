import { existsSync, readdirSync } from "node:fs";
import { createFakeCore } from "./fakeCore.ts";
import type { MockFeature } from "./types.ts";

// Node-only (not part of the app build, see tsconfig). The registry cannot load here because it pulls in .tsx views.
const folders = readdirSync(new URL("../features/", import.meta.url), { withFileTypes: true }).filter((d) => d.isDirectory() && existsSync(new URL(`../features/${d.name}/mock.ts`, import.meta.url)));
const mocks = await Promise.all(
  folders.map(async (d): Promise<MockFeature> => {
    const loaded: Record<string, MockFeature> = await import(`../features/${d.name}/mock.ts`);
    const mock = loaded[`${d.name}Mock`];
    if (!mock) throw new Error(`features/${d.name}/mock.ts exports no ${d.name}Mock`);
    return mock;
  }),
);

export const { initialState, applyCommand, tick } = createFakeCore(mocks);
