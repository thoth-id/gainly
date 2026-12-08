import type { ReactNode } from "react";
import { cx } from "./cx.ts";
import { Icon, type IconName } from "./Icon.tsx";

type AlertTone = "neutral" | "info" | "success" | "warning" | "danger";

const ALERT_ICON: Record<AlertTone, IconName> = { neutral: "info", info: "info", success: "check_circle", warning: "warning", danger: "error" };

interface AlertProps {
  tone?: AlertTone;
  title?: string;
  action?: ReactNode;
  /** False when the message is already announced through the live region, so it is not read twice. */
  live?: boolean;
  className?: string;
  children?: ReactNode;
}

export function Alert({ tone = "neutral", title, action, live = true, className, children }: AlertProps): ReactNode {
  const role = !live ? undefined : tone === "danger" || tone === "warning" ? "alert" : "status";
  return (
    <div role={role} className={cx("g-alert", `g-alert--${tone}`, className)}>
      <Icon name={ALERT_ICON[tone]} />
      <div className="g-alert-body">
        {title && <strong className="g-alert-title">{title}</strong>}
        {children && <div className="g-alert-text">{children}</div>}
      </div>
      {action && <div className="g-alert-action">{action}</div>}
    </div>
  );
}
