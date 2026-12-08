import type { ReactNode } from "react";
import { registry } from "../index.ts";
import { Dialog } from "../../shared/ui/Dialog.tsx";

export function ShortcutsDialog({ onClose }: { onClose: () => void }): ReactNode {
  return (
    <Dialog title="Keyboard shortcuts" description="Shortcuts are off while you type in a field or hold Ctrl, Cmd or Alt." size="lg" flush onClose={onClose}>
      {registry.groups.map(({ scope, title, shortcuts }) => (
        <section key={scope} aria-labelledby={`shortcuts-${scope}`}>
          <h3 className="dlg-group" id={`shortcuts-${scope}`}>
            {title}
          </h3>
          <dl>
            {shortcuts.map((d) => (
              <div key={d.id} className="dlg-row">
                <dt>{d.description}</dt>
                <dd className="shortcut-keys">
                  {d.keys.map((k, i) => (
                    <kbd key={i} className="g-kbd">
                      {k}
                    </kbd>
                  ))}
                </dd>
              </div>
            ))}
          </dl>
        </section>
      ))}
      <div className="dlg-notes">
        <p>On the Soundboard, tiles are buttons: Enter or Space plays, the arrow keys move between tiles.</p>
        <p>Faders and knobs take the arrow keys (fine), Page Up and Page Down (coarse), Home and End. Drag a knob up or down, with Shift for fine control.</p>
      </div>
    </Dialog>
  );
}
