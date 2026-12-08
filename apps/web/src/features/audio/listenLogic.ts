import type { Listen } from "@app/client";

export const LISTEN_OPTIONS: readonly Listen[] = ["personal", "chat", "stream", "none"];

const LISTEN_LABEL: Record<Listen, string> = { personal: "Personal", chat: "Chat", stream: "Stream", none: "None" };

export function listenLabel(listen: Listen): string {
  return LISTEN_LABEL[listen];
}

export function nextListen(listen: Listen): Listen {
  const index = LISTEN_OPTIONS.indexOf(listen);
  return LISTEN_OPTIONS[(index + 1) % LISTEN_OPTIONS.length] ?? "personal";
}

export function listenBadge(listen: Listen): string | null {
  if (listen === "personal") return null;
  return listen === "none" ? "Hearing nothing" : `Hearing ${LISTEN_LABEL[listen]}`;
}

export function listenAnnouncement(listen: Listen): string {
  return listen === "none" ? "Headphones silent" : `Listening to ${LISTEN_LABEL[listen]}`;
}

export function listenTitle(listen: Listen): string {
  switch (listen) {
    case "personal":
      return "Your headphones play the Personal mix";
    case "none":
      return "Your headphones are silent. Chat and Stream still go to their devices";
    default:
      return `Your headphones play the ${LISTEN_LABEL[listen]} mix as its device gets it, at the Personal level`;
  }
}
