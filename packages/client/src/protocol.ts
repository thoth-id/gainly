import type { MixId } from "./generated/MixId.ts";
import type { Source } from "./generated/Source.ts";

export const PROTOCOL_VERSION = 1;

export const MIX_IDS: readonly MixId[] = ["personal", "chat", "stream"];

export type SourceKindId = Source["kind"];
