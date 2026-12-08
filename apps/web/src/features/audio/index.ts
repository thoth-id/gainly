import { AudioActions } from "./AudioActions.tsx";
import { AudioUiProvider } from "./AudioUi.tsx";
import { Console } from "./Console.tsx";
import { defineFeature } from "../types.ts";
import { audioDescription } from "./description.ts";
import { EngineBlock } from "./EngineBlock.tsx";
import { EngineWatch } from "./EngineWatch.tsx";
import { AUDIO_SHORTCUTS } from "./shortcuts.ts";
import "./audio.css";
import "./appsDialog.css";
import { audioMock } from "./mock.ts";

export const audio = defineFeature({
  id: "audio",
  order: 1,
  views: [{ id: "audio", label: "Audio", icon: "tune", description: audioDescription, component: Console, actions: AudioActions }],
  shortcuts: AUDIO_SHORTCUTS,
  coreProviders: [AudioUiProvider],
  sidebar: [{ id: "engine", order: 20, when: "ready", component: EngineBlock }],
  background: [EngineWatch],
  mock: audioMock,
});
