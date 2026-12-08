import type { Source, VideoState } from "@app/client";

const PREVIEW_WIDTH = 640;

function sourceColor(source: Source | undefined): string {
  if (!source) return "#555555";
  if (source.kind === "color") return source.settings.color;
  let hash = 0;
  for (const ch of source.id) hash = (hash * 31 + ch.charCodeAt(0)) % 360;
  return `hsl(${hash} 55% 42%)`;
}

export async function renderPreview(video: VideoState): Promise<Blob> {
  const width = PREVIEW_WIDTH;
  const height = Math.round((width * video.canvas.height) / video.canvas.width);
  const canvas = new OffscreenCanvas(width, height);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no 2d context");
  ctx.fillStyle = "#000000";
  ctx.fillRect(0, 0, width, height);
  const scene = video.scenes.find((s) => s.id === video.activeSceneId);
  for (const layer of scene?.layers ?? []) {
    if (!layer.visible) continue;
    const source = video.sources.find((s) => s.id === layer.sourceId);
    const x = layer.rect.x * width;
    const y = layer.rect.y * height;
    const w = layer.rect.w * width;
    const h = layer.rect.h * height;
    ctx.globalAlpha = layer.opacity;
    ctx.fillStyle = sourceColor(source);
    ctx.fillRect(x, y, w, h);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1;
    ctx.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);
    ctx.fillStyle = "#ffffff";
    ctx.font = "16px system-ui, sans-serif";
    ctx.textBaseline = "top";
    ctx.fillText(`${source?.name ?? "missing"} (${layer.fit})`, x + 8, y + 8, Math.max(0, w - 16));
  }
  ctx.fillStyle = "#ffffff";
  ctx.font = "12px ui-monospace, monospace";
  ctx.textBaseline = "bottom";
  ctx.fillText(new Date().toLocaleTimeString(), 8, height - 6);
  return canvas.convertToBlob({ type: "image/jpeg", quality: 0.7 });
}
