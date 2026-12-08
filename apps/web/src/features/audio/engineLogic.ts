import type { EngineStatus } from "@app/client";
import { formatKilohertz, plural } from "../../shared/format.ts";
import type { BadgeTone } from "../talk/talkLogic.ts";

export function engineBadge(engine: Pick<EngineStatus, "running">): { label: string; tone: BadgeTone } {
  return engine.running ? { label: "Running", tone: "neutral" } : { label: "Stopped", tone: "danger" };
}

export function engineFacts(engine: Pick<EngineStatus, "sampleRate" | "xruns" | "driverInstalled">): string[] {
  return [`${formatKilohertz(engine.sampleRate)} · ${plural(engine.xruns, "xrun")}`, engine.driverInstalled ? "Driver installed" : "Driver not installed"];
}
