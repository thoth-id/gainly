import { createContext, useContext, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Channel, IconName } from "@app/client";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { isDrag } from "../../shared/editLogic.ts";
import { Icon } from "../../shared/ui/Icon.tsx";
import { slotAt } from "../../shared/reorderLogic.ts";
import { EFFECT_INFO, findEffect, planDrop, type DropPlan, type DropTarget, type EffectSource } from "./effectsLogic.ts";

const NOTICE_MS = 5000;

interface Active {
  source: EffectSource;
  x: number;
  y: number;
  target: DropTarget | null;
  plan: DropPlan | null;
}

interface Notice {
  channel: string;
  text: string;
}

interface EffectDrag {
  active: Active | null;
  /** Why the last drop was refused, for a few seconds. */
  notice: Notice | null;
  /** Starts a drag when the pointer moves from here; a press that does not move stays a click. */
  begin: (source: EffectSource, e: ReactPointerEvent) => void;
}

const EffectDragContext = createContext<EffectDrag | null>(null);

export function useEffectDrag(): EffectDrag {
  const drag = useContext(EffectDragContext);
  if (!drag) throw new Error("useEffectDrag needs an EffectDragProvider");
  return drag;
}

function hitTarget(x: number, y: number): DropTarget | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-effect-row], [data-strip][data-channel-id]");
  const channel = el?.dataset["channelId"];
  if (!el || !channel) return null;
  const rows = [...document.querySelectorAll<HTMLElement>(`[data-effect-row][data-channel-id="${CSS.escape(channel)}"]`)];
  const onRow = el.hasAttribute("data-effect-row");
  const mids = rows.map((r) => {
    const box = r.getBoundingClientRect();
    return box.top + box.height / 2;
  });
  return { channel, slot: onRow ? slotAt(mids, y) : rows.length };
}

function sourceLook(channels: readonly Channel[], source: EffectSource): { label: string; icon: IconName } | null {
  const kind = source.type === "palette" ? source.kind : findEffect(channels, source.effect)?.effect.kind;
  return kind ? { label: EFFECT_INFO[kind].label, icon: EFFECT_INFO[kind].icon } : null;
}

interface ChainDrop {
  /** Where a drop would land in the channel's chain; null when nothing is dragged over it or the drop changes nothing. */
  slot: number | null;
  /** Why the drop over this channel is refused, or why the last one was. */
  reason: string | null;
}

export function useChainDrop(channelId: string): ChainDrop {
  const { active, notice } = useEffectDrag();
  const over = active?.target?.channel === channelId ? active : null;
  const plan = over?.plan;
  return {
    slot: plan && plan.ok !== "none" ? (over?.target?.slot ?? null) : null,
    reason: plan?.ok === false ? plan.reason : notice?.channel === channelId ? notice.text : null,
  };
}

/** Drags an effect from the palette or a chip onto a channel. It works with the pointer on the page, like the grips of the lists. */
export function EffectDragProvider({ children }: { children: ReactNode }): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const [active, setActive] = useState<Active | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const channels = useRef(state.channels);
  channels.current = state.channels;
  const sendRef = useRef(send);
  sendRef.current = send;
  const announceRef = useRef(announce);
  announceRef.current = announce;
  const stop = useRef<(() => void) | null>(null);
  const noticeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => stop.current?.(), []);
  useEffect(
    () => () => {
      if (noticeTimer.current) clearTimeout(noticeTimer.current);
    },
    [],
  );

  const value = useMemo<EffectDrag>(() => {
    const refuse = (channel: string, text: string): void => {
      setNotice({ channel, text });
      announceRef.current(text);
      if (noticeTimer.current) clearTimeout(noticeTimer.current);
      noticeTimer.current = setTimeout(() => setNotice(null), NOTICE_MS);
    };

    const begin = (source: EffectSource, e: ReactPointerEvent): void => {
      if (!online || e.button !== 0) return;
      stop.current?.();
      const start = { x: e.clientX, y: e.clientY };
      let live: Active | null = null;

      const place = (x: number, y: number): Active => {
        const target = hitTarget(x, y);
        return { source, x, y, target, plan: target ? planDrop(channels.current, source, target) : null };
      };
      const onMove = (ev: PointerEvent): void => {
        if (!live && !isDrag(ev.clientX - start.x, ev.clientY - start.y)) return;
        live = place(ev.clientX, ev.clientY);
        setNotice(null);
        setActive(live);
      };
      const finish = (): void => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onCancel);
        window.removeEventListener("keydown", onKey, true);
        stop.current = null;
        setActive(null);
      };
      const onUp = (): void => {
        const done = live;
        finish();
        if (!done?.target || !done.plan) return;
        if (done.plan.ok === true) {
          void sendRef.current(done.plan.command);
          announceRef.current(done.plan.announcement);
        } else if (done.plan.ok === false) {
          refuse(done.target.channel, done.plan.reason);
        }
      };
      const onCancel = (): void => finish();
      const onKey = (ev: KeyboardEvent): void => {
        if (ev.key !== "Escape") return;
        ev.preventDefault();
        ev.stopPropagation();
        finish();
        announceRef.current("Move cancelled");
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onCancel);
      window.addEventListener("keydown", onKey, true);
      stop.current = finish;
    };

    return { active, notice, begin };
  }, [active, notice, online]);

  const look = active ? sourceLook(state.channels, active.source) : null;
  return (
    <EffectDragContext.Provider value={value}>
      {children}
      {active && look && createPortal(<Ghost x={active.x} y={active.y} label={look.label} icon={look.icon} plan={active.plan} />, document.body)}
    </EffectDragContext.Provider>
  );
}

function Ghost({ x, y, label, icon, plan }: { x: number; y: number; label: string; icon: IconName; plan: DropPlan | null }): ReactNode {
  return (
    <div className="fx-ghost" style={{ left: x, top: y }} data-ok={plan?.ok === false ? "false" : "true"} aria-hidden="true">
      <Icon name={icon} />
      <span>{label}</span>
    </div>
  );
}
