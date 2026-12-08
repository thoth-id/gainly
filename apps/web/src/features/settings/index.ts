import { defineFeature } from "../types.ts";
import { SettingsProvider } from "./SettingsProvider.tsx";
import { DevModeRow, ShortcutsRow, ThemeRow } from "./SettingsRows.tsx";
import { SETTINGS_SHORTCUTS } from "./shortcuts.ts";
import { ConnectionBlock, DevDiagnostics } from "./StatusBlocks.tsx";

export const settings = defineFeature({
  id: "settings",
  order: 0,
  shortcuts: SETTINGS_SHORTCUTS,
  providers: [SettingsProvider],
  settings: [
    { id: "theme", order: 10, component: ThemeRow },
    { id: "devMode", order: 20, component: DevModeRow },
    { id: "shortcuts", order: 30, component: ShortcutsRow },
  ],
  sidebar: [{ id: "connection", order: 20, when: "waiting", component: ConnectionBlock }],
  pageBottom: [DevDiagnostics],
});
