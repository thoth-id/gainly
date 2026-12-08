import { Icon } from "../../shared/ui/Icon.tsx";
import { useEffect, useRef, useState, type DragEvent, type LiHTMLAttributes, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { Channel } from "@app/client";
import { APP_DRAG_TYPE, acceptsApps, appHome, groupApps, withGhost, type AppItem } from "./routing.ts";
import { CHANNEL_ICON } from "../../shared/mixMeta.ts";
import { useIdItems } from "../../shared/devMode.tsx";
import { plural } from "../../shared/format.ts";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { Dialog } from "../../shared/ui/Dialog.tsx";
import { IconMark } from "../../shared/ui/IconMark.tsx";
import { useContextMenu } from "../../shared/ui/Menu.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { ICON_SM } from "../../shared/sizes.ts";

interface AppsDialogProps {
  apps: AppItem[];
  channels: Channel[];
  focusChannel: string | null;
  onRoute: (app: AppItem, channelId: string) => void;
  onClose: () => void;
}

// Apps with no channel to show them in (there is no System channel) get a group of their own.
const NO_CHANNEL = "none";

/** A list row whose right-click menu has the id entries; nothing opens while dev mode is off. */
function IdRow({ id, name, children, ...li }: { id: string; name: string } & LiHTMLAttributes<HTMLLIElement>): ReactNode {
  const context = useContextMenu(`Actions for ${name}`, useIdItems(id, false));
  return (
    <li {...li} {...context.props}>
      {children}
      {context.element}
    </li>
  );
}

export function AppsDialog({ apps, channels, focusChannel, onRoute, onClose }: AppsDialogProps): ReactNode {
  const { online } = useCore();
  const bodyRef = useRef<HTMLDivElement>(null);
  const moved = useRef<string | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);

  const targets = channels.filter(acceptsApps);
  const { byChannel, orphans } = groupApps(apps, channels);
  const draggedApp = dragging === null ? null : (apps.find((a) => a.bundleId === dragging) ?? null);

  useEffect(() => {
    // The dialog is opened by its own effect, which runs after this one.
    queueMicrotask(() => {
      const group = bodyRef.current?.querySelector<HTMLElement>(`[data-group="${CSS.escape(focusChannel ?? "")}"]`);
      group?.scrollIntoView({ block: "start" });
      group?.querySelector<HTMLElement>("select")?.focus({ preventScroll: true });
    });
  }, [focusChannel]);

  // A moved row is a new element under its new group; give the keyboard its place back.
  useEffect(() => {
    const id = moved.current;
    moved.current = null;
    if (id !== null) bodyRef.current?.querySelector<HTMLElement>(`select[data-app="${CSS.escape(id)}"]`)?.focus();
  }, [apps]);

  const move = (app: AppItem, channelId: string): void => {
    if (appHome(app, channels) === channelId) return;
    moved.current = app.bundleId;
    onRoute(app, channelId);
  };
  const endDrag = (): void => {
    setDragging(null);
    setOver(null);
  };
  const accepts = (e: DragEvent): boolean => online && e.dataTransfer.types.includes(APP_DRAG_TYPE);

  const renderRow = (app: AppItem, home: string | null): ReactNode => (
    <IdRow
      key={app.bundleId}
      id={app.bundleId}
      name={app.name}
      className="ap-row"
      data-running={app.running}
      data-dragging={app.bundleId === dragging}
      draggable={online}
      onDragStart={(e) => {
        e.dataTransfer.setData(APP_DRAG_TYPE, app.bundleId);
        e.dataTransfer.effectAllowed = "move";
        setDragging(app.bundleId);
      }}
      onDragEnd={endDrag}
    >
      <Icon name="drag_indicator" size={ICON_SM} className="ap-grip" />
      <AppIcon bundleId={app.bundleId} version={app.iconVersion} size={20} dim={!app.running} />
      <span className="ap-name" title={app.name}>
        {app.name}
      </span>
      {!app.running && <Badge>Not running</Badge>}
      <div className="g-native ap-select">
        <select
          className="g-input g-native-select"
          data-app={app.bundleId}
          aria-label={`Channel for ${app.name}`}
          value={home ?? ""}
          disabled={!online}
          onChange={(e) => move(app, e.target.value)}
        >
          {home === null && (
            <option value="" disabled>
              No channel
            </option>
          )}
          {targets.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
        <Icon name="keyboard_arrow_down" size={ICON_SM} className="g-native-icon" />
      </div>
    </IdRow>
  );

  const group = (id: string, label: string, channel: Channel | null, list: AppItem[], droppable: boolean): ReactNode => {
    const listed = droppable ? withGhost(list, over === id && draggedApp !== null && appHome(draggedApp, channels) !== id ? draggedApp : null) : list.map((a) => ({ ...a, ghost: false }));
    const target = droppable && draggedApp !== null && appHome(draggedApp, channels) !== id;
    return (
      <section
        key={id}
        className="ap-group"
        data-group={id}
        data-drop-target={target}
        data-dropping={target && over === id}
        aria-labelledby={`apps-group-${id}`}
        onDragOver={(e) => {
          if (!droppable || !accepts(e)) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = "move";
          setOver(id);
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(null);
        }}
        onDrop={(e) => {
          if (!droppable || !accepts(e)) return;
          e.preventDefault();
          const app = apps.find((a) => a.bundleId === e.dataTransfer.getData(APP_DRAG_TYPE));
          endDrag();
          if (app) move(app, id);
        }}
      >
        <h3 className="dlg-group ap-title" id={`apps-group-${id}`}>
          {channel !== null && <IconMark appearance={channel.appearance} fallback={CHANNEL_ICON[channel.kind]} size="md" />}
          <span className="ap-title-name">{label}</span>
          <span className="caption">{plural(list.length, "app")}</span>
        </h3>
        {listed.length === 0 ? (
          <p className="ap-empty">{droppable ? "No apps. Drop one here." : "No apps"}</p>
        ) : (
          <ul aria-labelledby={`apps-group-${id}`}>
            {listed.map((a) =>
              a.ghost ? (
                <li key={a.bundleId} className="ap-row ap-ghost" aria-hidden="true">
                  <AppIcon bundleId={a.bundleId} version={a.iconVersion} size={20} />
                  <span className="ap-name">{a.name}</span>
                </li>
              ) : (
                renderRow(a, droppable ? id : null)
              ),
            )}
          </ul>
        )}
      </section>
    );
  };

  return (
    <Dialog
      title="Apps"
      description="Choose the channel each app plays through, or drag an app to another group. Apps on System follow it."
      size="lg"
      flush
      onClose={onClose}
      footer={<Button onClick={onClose}>Done</Button>}
    >
      <div className="ap-list" ref={bodyRef}>
        {targets.map((c) => group(c.id, c.name, c, byChannel.get(c.id) ?? [], true))}
        {orphans.length > 0 && group(NO_CHANNEL, "No channel", null, orphans, false)}
      </div>
    </Dialog>
  );
}
