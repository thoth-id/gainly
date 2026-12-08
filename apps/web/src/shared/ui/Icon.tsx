import type { ReactNode } from "react";
import { ICON_PATHS, ICON_VIEWBOX, type IconName } from "@app/client";
import { ICON_SM } from "../sizes.ts";

export type { IconName };

interface IconProps {
  name: IconName;
  size?: number;
  label?: string;
  className?: string;
}

export function Icon({ name, size = ICON_SM, label, className }: IconProps): ReactNode {
  return (
    <svg
      className={className ? `icon ${className}` : "icon"}
      width={size}
      height={size}
      viewBox={ICON_VIEWBOX}
      fill="currentColor"
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      focusable="false"
    >
      <path d={ICON_PATHS[name]} />
    </svg>
  );
}
