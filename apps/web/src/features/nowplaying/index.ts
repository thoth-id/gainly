import { NowPlayingView, PauseAllButton } from "./NowPlayingView.tsx";
import { defineFeature } from "../types.ts";
import "./nowplaying.css";
import { nowplayingMock } from "./mock.ts";

export const nowplaying = defineFeature({
  id: "nowplaying",
  order: 6,
  views: [
    {
      id: "nowplaying",
      label: "Now playing",
      icon: "music_note",
      description: () => "Music, Spotify and browser tabs, controlled from one place.",
      component: NowPlayingView,
      actions: PauseAllButton,
    },
  ],
  mock: nowplayingMock,
});
