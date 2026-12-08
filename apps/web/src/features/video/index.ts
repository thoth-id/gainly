import { VideoView } from "./VideoView.tsx";
import { defineFeature } from "../types.ts";
import { VIDEO_SHORTCUTS } from "./shortcuts.ts";
import "./video.css";
import { videoMock } from "./mock.ts";

export const video = defineFeature({
  id: "video",
  order: 4,
  views: [
    {
      id: "video",
      label: "Video",
      icon: "videocam",
      description: () => "Scenes go to the output window.",
      component: VideoView,
    },
  ],
  shortcuts: VIDEO_SHORTCUTS,
  mock: videoMock,
});
