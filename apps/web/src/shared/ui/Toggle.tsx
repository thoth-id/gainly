import type { ButtonHTMLAttributes, ReactNode } from "react";
import { cx } from "./cx.ts";
import { Icon, type IconName } from "./Icon.tsx";

interface ToggleProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange"> {
  pressed: boolean;
  onChange: (pressed: boolean) => void;
  icon?: IconName;
  size?: "sm" | "md";
}

export function Toggle({ pressed, onChange, icon, size = "sm", className, type = "button", children, ...rest }: ToggleProps): ReactNode {
  return (
    <button
      type={type}
      className={cx("g-btn", "g-toggle", `g-btn--${size}`, !children && "g-btn--icon", className)}
      aria-pressed={pressed}
      onClick={() => onChange(!pressed)}
      {...rest}
    >
      {icon && <Icon name={icon} />}
      {children}
    </button>
  );
}
