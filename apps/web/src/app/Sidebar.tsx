import type { ReactNode } from "react";
import type { ConnectionStatus } from "@app/client";
import { registry, shortcutAttr } from "../features/index.ts";
import { Icon } from "../shared/ui/Icon.tsx";
import { ICON_MD } from "../shared/sizes.ts";
import { useNavigation } from "./navigation.tsx";
import { SettingsPopover } from "./SettingsPopover.tsx";

interface SidebarProps {
  product: string;
  status: ConnectionStatus;
  ready: boolean;
}

export function Sidebar({ product, status, ready }: SidebarProps): ReactNode {
  const { view, navigate } = useNavigation();
  const blocks = registry.sidebar.filter((b) => (b.when === "ready") === ready);
  return (
    <aside className="sidebar">
      <div className="side-brand">
        <span className="side-mark" aria-hidden="true">
          <span />
          <span />
          <span />
          <span />
        </span>
        <span className="side-name">{product}</span>
        <SettingsPopover />
      </div>
      <div className="side-body">
        <nav aria-label="Sections">
          <ul className="side-nav">
            {registry.views.map(({ id, label, icon, key, shortcut }) => (
              <li key={id}>
                <button
                  type="button"
                  className="side-link"
                  aria-current={view === id ? "page" : undefined}
                  aria-keyshortcuts={shortcutAttr(shortcut)}
                  onClick={() => navigate(id)}
                >
                  <Icon name={icon} size={ICON_MD} />
                  <span className="side-label">{label}</span>
                  <kbd className="g-kbd" aria-hidden="true">
                    {key}
                  </kbd>
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <div className="side-status">
          {blocks.map(({ id, component: Block }) => (
            <Block key={id} status={status} />
          ))}
        </div>
      </div>
    </aside>
  );
}
