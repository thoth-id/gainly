import type { ReactNode } from "react";
import { Icon } from "./Icon.tsx";
import { GLYPH_ICON, type GlyphId, type Appearance } from "@app/client";
import { ICON_LG, ICON_MD, ICON_SM } from "../sizes.ts";

interface IconMarkProps {
  appearance: Appearance;
  fallback: GlyphId;
  size?: "sm" | "md" | "lg";
  className?: string;
}

export function Glyph({ glyph, size }: { glyph: GlyphId; size: number }): ReactNode {
  return <Icon name={GLYPH_ICON[glyph]} size={size} />;
}

const GLYPH_SIZE = { sm: ICON_SM, md: ICON_MD, lg: ICON_LG } as const;

/** The channel or mix glyph in ink. Only the icon tells channels apart; the stored color is not drawn. */
export function IconMark({ appearance, fallback, size = "md", className = "" }: IconMarkProps): ReactNode {
  return (
    <span className={`icon-mark ${size} ${className}`.trim()} aria-hidden="true">
      <Glyph glyph={appearance.icon ?? fallback} size={GLYPH_SIZE[size]} />
    </span>
  );
}
