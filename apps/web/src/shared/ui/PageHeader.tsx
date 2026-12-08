import type { ReactNode } from "react";

interface PageHeaderProps {
  title: string;
  description?: string;
  actions?: ReactNode;
}

export function PageHeader({ title, description, actions }: PageHeaderProps): ReactNode {
  return (
    <header className="g-pageheader">
      <div className="g-pageheader-row">
        <div className="g-pageheader-text">
          <h1 className="g-h1">{title}</h1>
          {description && <p className="g-text g-muted">{description}</p>}
        </div>
        {actions && <div className="g-pageheader-actions">{actions}</div>}
      </div>
    </header>
  );
}
