export type AppIconSize = 16 | 20;

export interface AppIconSource {
  bundleId: string;
  /** RunningApp.iconVersion: changes when the app updates, so the browser drops the old icon. */
  version: string | null;
}

function url(source: AppIconSource, pixels: 32 | 64): string {
  const version = source.version === null ? "" : `&v=${encodeURIComponent(source.version)}`;
  return `/icons/${encodeURIComponent(source.bundleId)}.png?size=${pixels}${version}`;
}

export function iconUrls(source: AppIconSource): { src: string; srcSet: string } {
  return { src: url(source, 32), srcSet: `${url(source, 64)} 2x` };
}

// Bundle IDs that answered 404 (or failed to load), so lists do not ask again on every render.
const missing = new Set<string>();

export function isMissing(bundleId: string): boolean {
  return missing.has(bundleId);
}

export function markMissing(bundleId: string): void {
  missing.add(bundleId);
}

export function clearMissing(): void {
  missing.clear();
}
