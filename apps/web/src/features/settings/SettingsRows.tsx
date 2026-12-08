import type { ReactNode } from "react";
import { shortcutAttr } from "../index.ts";
import { THEME_PREFS, type ThemePref } from "./theme.ts";
import { Button } from "../../shared/ui/Button.tsx";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";
import { Switch } from "../../shared/ui/Switch.tsx";
import { useSettings } from "./SettingsProvider.tsx";

const THEME_LABEL: Record<ThemePref, string> = { system: "System", light: "Light", dark: "Dark" };
const THEME_ITEMS = THEME_PREFS.map((value) => ({ value, label: THEME_LABEL[value] }));

export function ThemeRow(): ReactNode {
  const { theme, setTheme } = useSettings();
  return (
    <div className="settings-field">
      <span className="settings-label">Theme</span>
      <SegmentedControl label="Theme" items={THEME_ITEMS} value={theme} onChange={setTheme} />
    </div>
  );
}

export function DevModeRow(): ReactNode {
  const { dev, setDev } = useSettings();
  return <Switch label="Developer mode" checked={dev} onChange={setDev} />;
}

export function ShortcutsRow(): ReactNode {
  const { openHelp } = useSettings();
  return (
    <Button size="sm" icon="keyboard" aria-keyshortcuts={shortcutAttr("help")} onClick={openHelp}>
      Keyboard shortcuts
    </Button>
  );
}
