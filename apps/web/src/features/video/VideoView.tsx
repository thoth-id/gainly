import { useState, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { Layer } from "@app/client";
import { shortcutAttr } from "../index.ts";
import { useShortcut } from "../../shared/hooks/useShortcuts.ts";
import { resolutionText } from "./videoLogic.ts";
import { CaptureCell, OutputCell, PermissionsCard, VideoCaptureBadge } from "./CameraPanels.tsx";
import { LayersPanel } from "./LayersPanel.tsx";
import { PreviewCanvas } from "./PreviewCanvas.tsx";
import { ScenesPanel } from "./ScenesPanel.tsx";
import { SourcesPanel } from "./SourcesPanel.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Toggle } from "../../shared/ui/Toggle.tsx";

export function VideoView(): ReactNode {
  const { state, online, send } = useCore();
  const { video } = state;
  const [editId, setEditId] = useState<string | null>(null);
  const [layerId, setLayerId] = useState<string | null>(null);
  const [showPreview, setShowPreview] = useState(true);

  useShortcut("goScene", (slot) => {
    const scene = slot === null ? undefined : video.scenes[slot - 1];
    if (!scene || !online) return false;
    setEditId(null);
    setLayerId(null);
    void send({ type: "setActiveScene", scene: scene.id });
  });
  useShortcut("toggleOutput", () => {
    if (online) void send({ type: "setOutputWindow", open: !video.outputWindow.open });
  });
  useShortcut("togglePreview", () => setShowPreview((v) => !v));

  const live = video.scenes.find((s) => s.id === video.activeSceneId) ?? video.scenes[0];
  const scene = video.scenes.find((s) => s.id === editId) ?? live;
  if (!scene || !live) return <p className="muted">No scenes.</p>;
  const sourceName = (layer: Layer): string => video.sources.find((s) => s.id === layer.sourceId)?.name ?? "Missing source";
  const selectedId = scene.layers.some((l) => l.id === layerId) ? layerId : null;
  const outputOpen = video.outputWindow.open;

  const edit = (sceneId: string | null): void => {
    setEditId(sceneId);
    setLayerId(null);
  };

  return (
    <div className="video-frame">
      <div className="frame video">
        <ScenesPanel editingId={scene.id} onEdit={edit} />
        <section className="video-program" aria-labelledby="program-h">
          <div className="video-program-head">
            <h2 className="g-h3" id="program-h">
              Program: {live.name}
            </h2>
            <VideoCaptureBadge />
            <span className="caption">{resolutionText(video.canvas)}</span>
            <span className="video-spacer" />
            <Toggle
              icon={showPreview ? "visibility" : "visibility_off"}
              size="md"
              pressed={showPreview}
              aria-keyshortcuts={shortcutAttr("togglePreview")}
              title="Preview (P)"
              onChange={setShowPreview}
            >
              Preview
            </Toggle>
            <Button icon="screen_share" aria-keyshortcuts={shortcutAttr("toggleOutput")} title="Output window (O)" disabled={!online} onClick={() => void send({ type: "setOutputWindow", open: !outputOpen })}>
              {outputOpen ? "Close output window" : "Open output window"}
            </Button>
          </div>
          <PreviewCanvas scene={scene} showPreview={showPreview} selectedId={selectedId} onSelect={setLayerId} sourceName={sourceName} />
          <div className="video-strip">
            <CaptureCell />
            <OutputCell />
          </div>
          <PermissionsCard />
        </section>
        <aside className="video-side" aria-label="Layers and sources">
          <LayersPanel scene={scene} selectedId={selectedId} onSelect={setLayerId} />
          <SourcesPanel />
        </aside>
      </div>
    </div>
  );
}
