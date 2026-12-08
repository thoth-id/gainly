import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { ShortcutsDialog } from "./ShortcutsDialog.tsx";
import { DevModeProvider } from "../../shared/devMode.tsx";
import { loadDevMode, saveDevMode } from "../../shared/devMode.ts";
import { useShortcut } from "../../shared/hooks/useShortcuts.ts";
import { applyThemePref, followSystemTheme, loadThemePref, nextThemePref, saveThemePref, type ThemePref } from "./theme.ts";

interface SettingsApi {
  theme: ThemePref;
  setTheme: (theme: ThemePref) => void;
  dev: boolean;
  setDev: (dev: boolean) => void;
  openHelp: () => void;
}

const SettingsContext = createContext<SettingsApi | null>(null);

export function useSettings(): SettingsApi {
  const api = useContext(SettingsContext);
  if (!api) throw new Error("useSettings outside SettingsProvider");
  return api;
}

export function SettingsProvider({ children }: { children: ReactNode }): ReactNode {
  const announce = useAnnounce();
  const [theme, setTheme] = useState(loadThemePref);
  const [dev, setDev] = useState(loadDevMode);
  const [help, setHelp] = useState(false);

  useEffect(() => saveDevMode(dev), [dev]);

  useEffect(() => {
    applyThemePref(theme);
    saveThemePref(theme);
    return followSystemTheme(theme);
  }, [theme]);

  useShortcut("help", () => setHelp(true));
  useShortcut("theme", () => {
    const next = nextThemePref(theme);
    setTheme(next);
    announce(`Theme: ${next}`);
  });
  useShortcut("devMode", () => {
    setDev(!dev);
    announce(`Dev mode ${dev ? "off" : "on"}`);
  });

  const value = useMemo<SettingsApi>(() => ({ theme, setTheme, dev, setDev, openHelp: () => setHelp(true) }), [theme, dev]);
  return (
    <SettingsContext.Provider value={value}>
      <DevModeProvider enabled={dev}>{children}</DevModeProvider>
      {help && <ShortcutsDialog onClose={() => setHelp(false)} />}
    </SettingsContext.Provider>
  );
}
