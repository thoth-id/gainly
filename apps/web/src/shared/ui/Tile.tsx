import type { ReactNode } from "react";
import type { GlyphId } from "@app/client";
import { Glyph } from "./IconMark.tsx";
import { ICON_LG, ICON_MD } from "../sizes.ts";

interface TileProps {
  glyph: GlyphId;
  size?: "md" | "lg";
  action?: { label: string; title?: string; disabled?: boolean; onClick: () => void };
}

export function Tile({ glyph, size = "md", action }: TileProps): ReactNode {
  const className = size === "lg" ? "tile tile--lg" : "tile";
  const mark = <Glyph glyph={glyph} size={size === "lg" ? ICON_LG : ICON_MD} />;
  if (!action) {
    return (
      <span className={className} aria-hidden="true">
        {mark}
      </span>
    );
  }
  return (
    <button type="button" className={className} aria-label={action.label} title={action.title} disabled={action.disabled} onClick={action.onClick}>
      {mark}
    </button>
  );
}
