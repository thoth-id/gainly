import { useEffect, useState } from "react";

const POLL_MS = 200;

// Polls the core's preview frame while the tab is visible. The caller mounts it only while the
// Video view is on screen. Returns an object URL, or null when there is no frame (204 or error).
export function usePreview(): string | null {
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    let running = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const controller = new AbortController();

    const tick = async (): Promise<void> => {
      timer = null;
      if (!alive || document.hidden) {
        running = false;
        return;
      }
      let next: string | null = null;
      try {
        const res = await fetch("/api/v1/preview.jpg", { cache: "no-store", signal: controller.signal });
        if (res.status === 200) next = URL.createObjectURL(await res.blob());
      } catch {
        next = null;
      }
      if (!alive) {
        if (next) URL.revokeObjectURL(next);
        return;
      }
      setUrl(next);
      timer = setTimeout(() => void tick(), POLL_MS);
    };

    const start = (): void => {
      if (running || document.hidden) return;
      running = true;
      void tick();
    };

    start();
    document.addEventListener("visibilitychange", start);
    return () => {
      alive = false;
      if (timer) clearTimeout(timer);
      controller.abort();
      document.removeEventListener("visibilitychange", start);
    };
  }, []);

  useEffect(
    () => () => {
      if (url) URL.revokeObjectURL(url);
    },
    [url],
  );

  return url;
}
