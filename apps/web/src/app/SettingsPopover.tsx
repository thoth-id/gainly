import type { ReactNode } from "react";
import { registry } from "../features/index.ts";
import { IconButton } from "../shared/ui/IconButton.tsx";
import { Popover } from "../shared/ui/Popover.tsx";

export function SettingsPopover(): ReactNode {
  return (
    <Popover
      label="Settings"
      trigger={({ toggle, ...aria }) => <IconButton icon="settings" label="Settings" variant="ghost" onClick={toggle} {...aria} />}
    >
      <div className="settings">
        {registry.settings.map(({ id, component: Row }) => (
          <Row key={id} />
        ))}
      </div>
    </Popover>
  );
}
