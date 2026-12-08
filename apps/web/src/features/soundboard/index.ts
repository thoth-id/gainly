import { SoundboardActions, SoundboardView } from "./SoundboardView.tsx";
import { defineFeature } from "../types.ts";
import { soundboardDescription } from "./description.ts";
import { SOUNDBOARD_SHORTCUTS } from "./shortcuts.ts";
import "./soundboard.css";
import { soundboardMock } from "./mock.ts";

export const soundboard = defineFeature({
  id: "soundboard",
  order: 3,
  views: [{ id: "soundboard", label: "Soundboard", icon: "grid_view", description: soundboardDescription, component: SoundboardView, actions: SoundboardActions }],
  shortcuts: SOUNDBOARD_SHORTCUTS,
  mock: soundboardMock,
});
