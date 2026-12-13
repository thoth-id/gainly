import { useEffect, useMemo, useRef, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from "react";
import type { IconName } from "@app/client";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { cx } from "../../shared/ui/cx.ts";
import { Icon } from "../../shared/ui/Icon.tsx";
import { TalkGesture } from "./talkGesture.ts";
import { sameTalkSpec, talkSpecActive, type TalkSpec } from "@app/client";
import { talkSpecCommand } from "./talkSpec.ts";

const isActivateKey = (key: string): boolean => key === " " || key === "Enter";

type Source = "pointer" | "key";

interface Press {
  /** The spec sent at press: the release must end this talk even if the channels or mixes changed meanwhile. */
  spec: TalkSpec;
  source: Source;
}

/** Hold, tap and keyboard handling of one Talk button, like a Stream Deck Talk key. */
function useTalkHold(spec: TalkSpec | null): {
  onPointerDown: (e: PointerEvent<HTMLButtonElement>) => void;
  onPointerUp: () => void;
  onPointerCancel: () => void;
  onLostPointerCapture: () => void;
  onKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => void;
  onKeyUp: (e: KeyboardEvent<HTMLButtonElement>) => void;
  onBlur: () => void;
  onClick: (e: { detail: number }) => void;
  onContextMenu: (e: MouseEvent) => void;
} {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const gesture = useMemo(() => new TalkGesture(), []);
  const live = useRef({ state, online, send, announce, spec });
  live.current = { state, online, send, announce, spec };
  const pressing = useRef<Press | null>(null);
  // A latch sent but not yet echoed back: a quick second tap must stop it, not latch again.
  const latchedSent = useRef<{ spec: TalkSpec; seen: boolean } | null>(null);

  const { talk } = state;
  useEffect(() => {
    const sent = latchedSent.current;
    if (!sent) return;
    if (talkSpecActive(talk, sent.spec)) sent.seen = true;
    else if (sent.seen || talk.active !== null) latchedSent.current = null;
  }, [talk]);

  const stop = (): void => {
    void live.current.send({ type: "stopTalk" });
    live.current.announce("Talk off");
    latchedSent.current = null;
  };

  const press = (source: Source): void => {
    const { state: s, online: on, send: tx, announce: say, spec: sp } = live.current;
    if (!sp || !on) return;
    const latchedHere = (talkSpecActive(s.talk, sp) && s.talk.active?.latched === true) || (latchedSent.current !== null && sameTalkSpec(latchedSent.current.spec, sp));
    const decision = gesture.down(latchedHere);
    if (decision === "ignore") return;
    pressing.current = { spec: sp, source };
    if (decision === "start") {
      void tx(talkSpecCommand(s, sp, false));
      say("Talk on");
    } else {
      stop();
    }
  };

  const release = (from: Source | "cancel"): void => {
    const held = pressing.current;
    if (!held || (from !== "cancel" && from !== held.source)) return;
    pressing.current = null;
    const result = from === "cancel" ? gesture.cancel() : gesture.up();
    const { state: s, send: tx } = live.current;
    if (result === "latch") {
      void tx(talkSpecCommand(s, held.spec, true));
      latchedSent.current = { spec: held.spec, seen: false };
      return;
    }
    // Another button may have replaced the talk since the press; that one is not ours to stop.
    if (result === "stop" && (s.talk.active === null || talkSpecActive(s.talk, held.spec))) stop();
  };

  const releaseRef = useRef(release);
  releaseRef.current = release;
  useEffect(() => {
    const lost = (): void => releaseRef.current("cancel");
    window.addEventListener("blur", lost);
    return () => {
      window.removeEventListener("blur", lost);
      releaseRef.current("cancel");
    };
  }, []);

  return {
    onPointerDown: (e) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      press("pointer");
    },
    onPointerUp: () => release("pointer"),
    onPointerCancel: () => release("cancel"),
    onLostPointerCapture: () => release("cancel"),
    onKeyDown: (e) => {
      if (!isActivateKey(e.key)) return;
      e.preventDefault();
      if (!e.repeat) press("key");
    },
    onKeyUp: (e) => {
      if (!isActivateKey(e.key)) return;
      e.preventDefault();
      release("key");
    },
    onBlur: () => release("cancel"),
    // Assistive technology activates with a click that has no pointer or key press: that is a tap.
    onClick: (e) => {
      if (e.detail !== 0) return;
      const { state: s, send: tx, announce: say, spec: sp } = live.current;
      if (!sp) return;
      if (talkSpecActive(s.talk, sp) && s.talk.active?.latched) {
        stop();
      } else {
        void tx(talkSpecCommand(s, sp, true));
        latchedSent.current = { spec: sp, seen: false };
        say("Talk on");
      }
    },
    // A long press on touch opens the context menu and cancels the pointer, which would cut the talk.
    onContextMenu: (e) => e.preventDefault(),
  };
}

interface TalkButtonProps {
  spec: TalkSpec | null;
  label: string;
  title: string;
  onAir: boolean;
  icon?: IconName;
  className?: string;
  /** Set for the sidebar button, which is a toggle that shows the talk it runs. */
  pressed?: boolean;
  children?: ReactNode;
}

/** A Talk button of any level. With no spec it explains why in its title and does nothing. */
export function TalkButton({ spec, label, title, onAir, icon = "mic", className, pressed, children }: TalkButtonProps): ReactNode {
  const { online } = useCore();
  const handlers = useTalkHold(spec);
  const off = !online || spec === null;
  return (
    <button
      type="button"
      className={cx("g-btn", "g-btn--sm", "talk-btn", pressed !== undefined && "g-toggle", !children && "g-btn--icon", className)}
      data-air={onAir}
      aria-pressed={pressed}
      aria-label={children ? undefined : onAir ? `${label}, on air` : label}
      aria-disabled={off || undefined}
      title={title}
      {...(off ? {} : handlers)}
    >
      <Icon name={icon} />
      {children}
    </button>
  );
}
