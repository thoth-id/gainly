import { storageKey } from "../../shared/storageKey.ts";

export type ThemePref = "system" | "light" | "dark";
type ResolvedTheme = "light" | "dark";

const THEME_KEY = storageKey("theme");
export const THEME_PREFS: readonly ThemePref[] = ["system", "light", "dark"];

export function parseThemePref(raw: string | null): ThemePref {
  return raw === "light" || raw === "dark" ? raw : "system";
}

export function resolveTheme(pref: ThemePref, systemDark: boolean): ResolvedTheme {
  if (pref === "system") return systemDark ? "dark" : "light";
  return pref;
}

export function nextThemePref(pref: ThemePref): ThemePref {
  return THEME_PREFS[(THEME_PREFS.indexOf(pref) + 1) % THEME_PREFS.length] ?? "system";
}

export function loadThemePref(): ThemePref {
  try {
    return parseThemePref(localStorage.getItem(THEME_KEY));
  } catch {
    return "system";
  }
}

export function saveThemePref(pref: ThemePref): void {
  try {
    if (pref === "system") localStorage.removeItem(THEME_KEY);
    else localStorage.setItem(THEME_KEY, pref);
  } catch {
    // Storage can be blocked; the choice then lasts for this session only.
  }
}

const DARK_QUERY = "(prefers-color-scheme: dark)";

// Grid's dark tokens only exist under [data-theme="dark"], so the attribute always holds the resolved theme.
export function applyThemePref(pref: ThemePref): void {
  document.documentElement.setAttribute("data-theme", resolveTheme(pref, matchMedia(DARK_QUERY).matches));
}

export function followSystemTheme(pref: ThemePref): () => void {
  if (pref !== "system") return () => {};
  const query = matchMedia(DARK_QUERY);
  const onChange = (): void => applyThemePref(pref);
  query.addEventListener("change", onChange);
  return () => query.removeEventListener("change", onChange);
}
