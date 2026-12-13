import { storageKey } from "../../shared/storageKey.ts";
import { DEFAULT_TALK_PREFS, parseTalkPrefs, type TalkPrefs } from "./talkSpec.ts";

const TALK_KEY = storageKey("talk");

export function loadTalkPrefs(): TalkPrefs {
  try {
    return parseTalkPrefs(localStorage.getItem(TALK_KEY));
  } catch {
    return DEFAULT_TALK_PREFS;
  }
}

export function saveTalkPrefs(prefs: TalkPrefs): void {
  try {
    if (prefs.mode === "pushToTalk" && prefs.open.length === 0 && prefs.close.length === 0) localStorage.removeItem(TALK_KEY);
    else localStorage.setItem(TALK_KEY, JSON.stringify(prefs));
  } catch {
    // Storage can be blocked; the choice then lasts for this session only.
  }
}
