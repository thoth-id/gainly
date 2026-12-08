import type { ComponentType } from "react";
import type { MockFeature } from "../mock/types.ts";
import type { ShortcutDef } from "../shared/shortcuts.ts";
import type { FeatureModule, Provider, SettingsRow, SidebarBlock, ViewSpec } from "./types.ts";

export type ViewIdOf<F> = F extends { readonly views: readonly (infer V)[] } ? (V extends { readonly id: infer I extends string } ? I : never) : never;

interface RegisteredView<Id extends string = string> extends Omit<ViewSpec, "id"> {
  id: Id;
  key: string;
  shortcut: `show:${Id}`;
}

interface ShortcutGroup {
  scope: string;
  title: string;
  shortcuts: ShortcutDef[];
}

interface Registry<ViewId extends string = string> {
  features: readonly FeatureModule[];
  views: readonly RegisteredView<ViewId>[];
  shortcuts: readonly ShortcutDef[];
  groups: readonly ShortcutGroup[];
  sidebar: readonly SidebarBlock[];
  settings: readonly SettingsRow[];
  providers: readonly Provider[];
  coreProviders: readonly Provider[];
  pageTop: readonly ComponentType[];
  pageBottom: readonly ComponentType[];
  background: readonly ComponentType[];
  mocks: readonly MockFeature[];
}

const GLOBAL_SCOPE = "global";

function unique(kind: string, ids: readonly string[]): void {
  const seen = new Set<string>();
  for (const id of ids) {
    if (seen.has(id)) throw new Error(`duplicate ${kind} "${id}"`);
    seen.add(id);
  }
}

export function buildRegistry<F extends FeatureModule>(modules: readonly F[]): Registry<ViewIdOf<F>> {
  const features = [...modules].sort((a, b) => a.order - b.order);
  const views = features
    .flatMap((f): readonly ViewSpec[] => f.views ?? [])
    .map((view, i) => {
      // The ids come from these same modules, so the type that lists them is exact.
      const id = view.id as ViewIdOf<F>;
      return { ...view, id, key: String(i + 1), shortcut: `show:${id}` as const };
    });
  if (views.length > 9) throw new Error("only nine views fit on the digit keys");

  const navigation: ShortcutDef[] = views.map((v) => ({
    id: v.shortcut,
    scope: GLOBAL_SCOPE,
    spec: { kind: "digit", shift: false, n: Number(v.key) },
    keys: [v.key],
    description: `Go to ${v.label}`,
  }));
  const own = features.flatMap((f) =>
    (f.shortcuts ?? []).map<ShortcutDef & { first?: boolean }>(({ global, ...def }) => ({ ...def, scope: global ? GLOBAL_SCOPE : f.id })),
  );
  const ordered: (ShortcutDef & { first?: boolean })[] = [...own.filter((d) => d.first), ...navigation, ...own.filter((d) => !d.first)];
  const shortcuts: ShortcutDef[] = ordered.map(({ first: _first, ...def }) => def);

  const sidebar = features.flatMap((f) => f.sidebar ?? []).sort((a, b) => a.order - b.order);
  const settings = features.flatMap((f) => f.settings ?? []).sort((a, b) => a.order - b.order);

  unique("feature", features.map((f) => f.id));
  unique("view", views.map((v) => v.id));
  unique("shortcut", shortcuts.map((d) => d.id));
  unique("shortcut key", shortcuts.map((d) => JSON.stringify(d.spec)));
  unique("sidebar block", sidebar.map((b) => b.id));
  unique("settings row", settings.map((r) => r.id));

  const groups: ShortcutGroup[] = [{ scope: GLOBAL_SCOPE, title: "Everywhere", shortcuts: shortcuts.filter((d) => d.scope === GLOBAL_SCOPE) }];
  for (const f of features) {
    const scoped = shortcuts.filter((d) => d.scope === f.id);
    if (scoped.length > 0) groups.push({ scope: f.id, title: f.views?.[0]?.label ?? f.id, shortcuts: scoped });
  }

  return {
    features,
    views,
    shortcuts,
    groups,
    sidebar,
    settings,
    providers: features.flatMap((f) => f.providers ?? []),
    coreProviders: features.flatMap((f) => f.coreProviders ?? []),
    pageTop: features.flatMap((f) => f.pageTop ?? []),
    pageBottom: features.flatMap((f) => f.pageBottom ?? []),
    background: features.flatMap((f) => f.background ?? []),
    mocks: features.flatMap((f) => f.mock ?? []),
  };
}
