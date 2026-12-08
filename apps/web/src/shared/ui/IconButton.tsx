import type { ReactNode } from "react";
import { shortcutAttr, shortcutKeys, type ShortcutId } from "../../features/index.ts";
import { Icon, type IconName } from "./Icon.tsx";

interface IconButtonProps {
  icon: IconName;
  label: string;
  onClick?: () => void;
  pressed?: boolean;
  disabled?: boolean;
  variant?: "default" | "primary" | "danger" | "ghost";
  shortcut?: ShortcutId;
  showLabel?: boolean;
  className?: string;
  "aria-expanded"?: boolean;
  "aria-controls"?: string;
  "aria-haspopup"?: "dialog" | "menu";
}

const VARIANT = { default: "secondary", primary: "primary", danger: "danger", ghost: "ghost" } as const;

export function IconButton({
  icon,
  label,
  onClick,
  pressed,
  disabled,
  variant = "default",
  shortcut,
  showLabel = false,
  className = "",
  ...aria
}: IconButtonProps): ReactNode {
  const keys = shortcut ? shortcutKeys(shortcut) : undefined;
  return (
    <button
      type="button"
      className={`g-btn g-btn--${VARIANT[variant]} g-btn--md${showLabel ? "" : " g-btn--icon"}${pressed !== undefined ? " g-toggle" : ""} ${className}`.trim()}
      aria-label={showLabel ? undefined : label}
      aria-pressed={pressed}
      aria-keyshortcuts={shortcut ? shortcutAttr(shortcut) : undefined}
      title={keys ? `${label} (${keys})` : showLabel ? undefined : label}
      disabled={disabled}
      onClick={onClick}
      {...aria}
    >
      <Icon name={icon} />
      {showLabel && <span>{label}</span>}
    </button>
  );
}
