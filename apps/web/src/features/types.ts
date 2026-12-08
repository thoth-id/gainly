import type { ComponentType, ReactNode } from "react";
import type { ConnectionStatus, IconName, State } from "@app/client";
import type { MockFeature } from "../mock/types.ts";
import type { KeySpec } from "../shared/shortcuts.ts";

export interface ViewSpec {
  id: string;
  label: string;
  icon: IconName;
  description: (state: State) => string;
  component: ComponentType;
  actions?: ComponentType;
}

export interface FeatureShortcut {
  id: string;
  /** Listed under "Everywhere" instead of under the feature's own group. */
  global?: boolean;
  /** Listed before the view keys. */
  first?: boolean;
  spec: KeySpec;
  keys: readonly string[];
  description: string;
}

export interface SidebarBlockProps {
  status: ConnectionStatus;
}

/** A block under the section list. "ready" blocks need the core state; "waiting" ones show until it arrives. */
export interface SidebarBlock {
  id: string;
  order: number;
  when: "ready" | "waiting";
  component: ComponentType<SidebarBlockProps>;
}

export interface SettingsRow {
  id: string;
  order: number;
  component: ComponentType;
}

export type Provider = ComponentType<{ children: ReactNode }>;

export interface FeatureModule {
  id: string;
  order: number;
  views?: readonly ViewSpec[];
  shortcuts?: readonly FeatureShortcut[];
  sidebar?: readonly SidebarBlock[];
  settings?: readonly SettingsRow[];
  /** Wrap the whole shell, outside the core state. */
  providers?: readonly Provider[];
  /** Wrap the page, with the core state at hand. */
  coreProviders?: readonly Provider[];
  pageTop?: readonly ComponentType[];
  pageBottom?: readonly ComponentType[];
  /** Mounted with the core state, drawing nothing: a home for hooks such as shortcuts. */
  background?: readonly ComponentType[];
  mock?: MockFeature;
}

export function defineFeature<const F extends FeatureModule>(feature: F): F {
  return feature;
}
