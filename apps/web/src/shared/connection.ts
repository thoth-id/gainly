import type { ConnectionStatus } from "@app/client";
import type { BadgeTone } from "../features/talk/talkLogic.ts";

export function connectionBadge(status: ConnectionStatus): { label: string; tone: BadgeTone } {
  if (status === "online") return { label: "Online", tone: "success" };
  if (status === "connecting") return { label: "Connecting", tone: "warning" };
  return { label: "Offline", tone: "danger" };
}
