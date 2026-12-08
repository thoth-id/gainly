import { PauseMediaHints, PauseMediaShortcut } from "./PauseMedia.tsx";
import { defineFeature } from "../types.ts";
import { MicBlock } from "./MicBlock.tsx";
import { TALK_SHORTCUTS } from "./shortcuts.ts";
import { talkMock } from "./mock.ts";

export const talk = defineFeature({
  id: "talk",
  order: 7,
  shortcuts: TALK_SHORTCUTS,
  sidebar: [{ id: "mic", order: 10, when: "ready", component: MicBlock }],
  pageTop: [PauseMediaHints],
  background: [PauseMediaShortcut],
  mock: talkMock,
});
