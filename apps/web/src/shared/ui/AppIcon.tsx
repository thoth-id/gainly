import { Icon } from "./Icon.tsx";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { iconUrls, isMissing, markMissing, type AppIconSize, type AppIconSource } from "../appIconLogic.ts";
import { ICON_SM } from "../sizes.ts";

interface AppIconProps extends AppIconSource {
  size?: AppIconSize;
  dim?: boolean;
}

// The dev server has no core behind `?mock`, so the icon request would only fail.
const mockMode = (): boolean => typeof location !== "undefined" && new URLSearchParams(location.search).has("mock");

function Fallback({ size }: { size: AppIconSize }): ReactNode {
  return <Icon name="web_asset" className="app-icon-fallback" size={size} />;
}

function Loaded({ bundleId, version, size }: Required<Omit<AppIconProps, "dim">>): ReactNode {
  const [state, setState] = useState<"loading" | "ready" | "failed">(() => (isMissing(bundleId) || mockMode() ? "failed" : "loading"));
  const ref = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const img = ref.current;
    if (img?.complete && img.naturalWidth > 0) setState("ready");
  }, []);
  if (state === "failed") return <Fallback size={size} />;
  const { src, srcSet } = iconUrls({ bundleId, version });
  return (
    <img
      ref={ref}
      className="app-icon-img"
      data-state={state}
      src={src}
      srcSet={srcSet}
      width={size}
      height={size}
      loading="lazy"
      decoding="async"
      alt=""
      draggable={false}
      onLoad={() => setState("ready")}
      onError={() => {
        markMissing(bundleId);
        setState("failed");
      }}
    />
  );
}

// The app's own icon: no background, border or filter. The name is always next to it, hence alt="".
export function AppIcon({ bundleId, version, size = ICON_SM, dim = false }: AppIconProps): ReactNode {
  return (
    <span className="app-icon" data-size={size} data-dim={dim} aria-hidden="true">
      <Loaded key={`${bundleId}|${version ?? ""}`} bundleId={bundleId} version={version} size={size} />
    </span>
  );
}
