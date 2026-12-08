import type { MockFeature } from "../../mock/types.ts";
import { applyVideoCommand, initialVideo, isVideoCommand } from "./mockVideo.ts";
import { renderPreview } from "./mockPreview.ts";

const MAX_IMAGE_BYTES = 20 * 1024 * 1024;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
}

const images = new Map<string, Blob>();
let nextImage = 1;

export const videoMock: MockFeature = {
  initial: () => ({ video: initialVideo() }),
  apply: (s, c) => (isVideoCommand(c) ? applyVideoCommand(s.video, c) : null),
  // The video runs while the switch is on (the mock's Video view is always watching).
  settle(s) {
    s.video.reasons = !s.video.enabled ? [] : s.video.outputWindow.open ? ["outputWindow", "preview"] : ["preview"];
    s.video.active = s.video.reasons.length > 0;
  },
  async http({ url, method, body }, s, changed) {
    if (url.pathname === "/api/v1/preview.jpg" && method === "GET") {
      return new Response(await renderPreview(s.video), { headers: { "Content-Type": "image/jpeg" } });
    }
    if (url.pathname === "/api/v1/images" && method === "POST") {
      if (!(body instanceof Blob)) return json({ ok: false, error: "empty body" }, 400);
      if (body.type !== "image/png" && body.type !== "image/jpeg") return json({ ok: false, error: "unsupported image type" }, 400);
      if (body.size > MAX_IMAGE_BYTES) return json({ ok: false, error: "image too large" }, 413);
      const bitmap = await createImageBitmap(body);
      const image = {
        id: `img-up-${nextImage++}`,
        name: url.searchParams.get("name") || "Image",
        width: bitmap.width,
        height: bitmap.height,
      };
      bitmap.close();
      images.set(image.id, body);
      s.video.images.push(image);
      changed();
      return json({ ok: true, image });
    }
    const match = /^\/api\/v1\/images\/([^/]+)$/.exec(url.pathname);
    if (match && method === "GET") {
      const blob = images.get(match[1] ?? "");
      return blob ? new Response(blob) : new Response(null, { status: 404 });
    }
    return null;
  },
};
