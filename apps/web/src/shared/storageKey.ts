export const STORAGE_PREFIX = "app.";

export function storageKey(name: string): string {
  return STORAGE_PREFIX + name;
}
