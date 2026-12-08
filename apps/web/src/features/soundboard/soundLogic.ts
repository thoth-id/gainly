import type { Sound, SoundMode, SoundUploadResponse } from "@app/client";
import { storageKey } from "../../shared/storageKey.ts";
import { postFile } from "../../shared/upload.ts";

export const MAX_SOUND_BYTES = 20 * 1024 * 1024;
const MAX_SOUND_SECONDS = 60;
export const MAX_SOUND_NAME = 64;
export const MAX_CATEGORY = 32;
const NO_CATEGORY = "No category";
export const SOUND_FORMATS = "wav, aiff, mp3, m4a, aac or caf";
export const SOUND_LIMITS = `Up to ${MAX_SOUND_BYTES / 1024 / 1024} MB and ${MAX_SOUND_SECONDS} s.`;

export const MODE_LABEL: Record<SoundMode, string> = { play: "Play", restart: "Restart", toggle: "Toggle" };
export const MODE_HINT: Record<SoundMode, string> = {
  play: "Every press starts another copy on top",
  restart: "A press stops it and starts again",
  toggle: "A press while it plays stops it",
};
export const SOUND_MODES: readonly SoundMode[] = ["play", "restart", "toggle"];

export const EMOJI_CHOICES: readonly string[] = [
  "😀", "😂", "🤣", "😎", "😍", "😭", "😡", "🤔", "😱", "🥳",
  "👍", "👎", "👏", "🙌", "👋", "💪", "🙏", "🔥", "💥", "⭐",
  "❤️", "💀", "👻", "🤖", "🎉", "🎵", "🎶", "🎤", "🎧", "🎸",
  "🥁", "📯", "🔔", "🚨", "📢", "💯", "✅", "❌", "🦆", "🐔",
];

const CONTENT_TYPES: Record<string, string> = {
  wav: "audio/wav",
  aiff: "audio/aiff",
  aif: "audio/aiff",
  mp3: "audio/mpeg",
  m4a: "audio/mp4",
  aac: "audio/aac",
  caf: "audio/x-caf",
};
const KNOWN_TYPES = new Set(Object.values(CONTENT_TYPES).concat(["audio/x-wav", "audio/x-m4a"]));

interface FileLike {
  name: string;
  type: string;
  size: number;
}

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

// The browser leaves the type empty for some formats (caf), so the extension decides first.
export function soundContentType(file: Pick<FileLike, "name" | "type">): string | null {
  const byExtension = CONTENT_TYPES[extensionOf(file.name)];
  if (byExtension) return byExtension;
  const declared = file.type.split(";")[0]?.trim().toLowerCase() ?? "";
  return KNOWN_TYPES.has(declared) ? declared : null;
}

export function soundFileProblem(file: FileLike): string | null {
  if (soundContentType(file) === null) return `${file.name}: use ${SOUND_FORMATS}`;
  if (file.size > MAX_SOUND_BYTES) return `${file.name} is larger than 20 MB`;
  if (file.size === 0) return `${file.name} is empty`;
  return null;
}

export function soundLabel(fileName: string): string {
  const base = fileName.replace(/\.[^.]+$/, "").replace(/\s+/g, " ").trim();
  return (base || "Sound").slice(0, MAX_SOUND_NAME);
}

type UploadResult = { sound: Sound } | { error: string };

export async function uploadSound(file: File, name: string = soundLabel(file.name)): Promise<UploadResult> {
  const type = soundContentType(file);
  if (type === null) return { error: `${file.name}: use ${SOUND_FORMATS}` };
  const posted = await postFile<SoundUploadResponse>("/api/v1/sounds", name, file, type);
  if (posted?.ok) return { sound: posted.body.sound };
  return { error: `${file.name}: ${posted?.body.error ?? "upload failed"}` };
}

interface SoundGroup {
  category: string | null;
  title: string;
  sounds: Sound[];
}

export function groupSounds(sounds: readonly Sound[]): SoundGroup[] {
  const named = new Map<string, Sound[]>();
  const loose: Sound[] = [];
  for (const sound of sounds) {
    if (sound.category === null) loose.push(sound);
    else named.set(sound.category, [...(named.get(sound.category) ?? []), sound]);
  }
  const groups: SoundGroup[] = [...named].map(([category, list]) => ({ category, title: category, sounds: list }));
  if (loose.length > 0) groups.push({ category: null, title: NO_CATEGORY, sounds: loose });
  return groups;
}

export function groupKey(category: string | null): string {
  return category === null ? "" : `c:${category}`;
}

export function moveTarget(sounds: readonly Sound[], id: string, step: -1 | 1): number | null {
  const from = sounds.findIndex((s) => s.id === id);
  const sound = sounds[from];
  if (!sound) return null;
  for (let i = from + step; i >= 0 && i < sounds.length; i += step) {
    if (sounds[i]?.category === sound.category) return i;
  }
  return null;
}

export function categoriesOf(sounds: readonly Sound[]): string[] {
  return [...new Set(sounds.flatMap((s) => (s.category === null ? [] : [s.category])))];
}

export interface RectLike {
  left: number;
  top: number;
  width: number;
  height: number;
}

export type GridKey = "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" | "Home" | "End";

const ROW_TOLERANCE = 4;

// Arrow keys over tiles laid out in wrapping rows: left and right step, up and down go to the
// tile in the next row whose center is closest. Returns the index to focus, or null at an edge.
export function gridMove(rects: readonly RectLike[], from: number, key: GridKey): number | null {
  const current = rects[from];
  if (!current) return null;
  if (key === "Home") return from === 0 ? null : 0;
  if (key === "End") return from === rects.length - 1 ? null : rects.length - 1;
  if (key === "ArrowLeft") return from > 0 ? from - 1 : null;
  if (key === "ArrowRight") return from < rects.length - 1 ? from + 1 : null;
  const down = key === "ArrowDown";
  const rows = rects.flatMap((r, i) => (down ? r.top > current.top + ROW_TOLERANCE : r.top < current.top - ROW_TOLERANCE) ? [{ r, i }] : []);
  if (rows.length === 0) return null;
  const nearest = rows.reduce((a, b) => (down ? (b.r.top < a.r.top ? b : a) : b.r.top > a.r.top ? b : a));
  const sameRow = rows.filter(({ r }) => Math.abs(r.top - nearest.r.top) <= ROW_TOLERANCE);
  const centerX = current.left + current.width / 2;
  const distance = ({ r }: { r: RectLike }): number => Math.abs(r.left + r.width / 2 - centerX);
  return sameRow.reduce((a, b) => (distance(b) < distance(a) ? b : a)).i;
}

const segmenter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : null;

// One grapheme that is an emoji, a flag or a keycap. Empty is allowed: it clears the emoji.
export function emojiProblem(value: string): string | null {
  const text = value.trim();
  if (text === "") return null;
  const parts = segmenter ? [...segmenter.segment(text)] : [...text].map((segment) => ({ segment }));
  const only = parts[0]?.segment;
  const looksLikeEmoji =
    only !== undefined && (/\p{Extended_Pictographic}/u.test(only) || /^[0-9#*]️?⃣$/u.test(only) || /^\p{Regional_Indicator}{2}$/u.test(only));
  return parts.length === 1 && looksLikeEmoji ? null : "Use a single emoji";
}

const COLLAPSED_KEY = storageKey("soundboard.collapsed");

export function loadCollapsed(): Set<string> {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    return new Set(Array.isArray(raw) ? raw.filter((v): v is string => typeof v === "string") : []);
  } catch {
    return new Set();
  }
}

export function saveCollapsed(collapsed: ReadonlySet<string>): void {
  try {
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]));
  } catch {
    // Storage can be blocked; the groups then reopen on the next visit.
  }
}
