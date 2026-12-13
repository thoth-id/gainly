import { Icon } from "../../shared/ui/Icon.tsx";
import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { Scene } from "@app/client";
import { sceneIcon, sceneMeta, shiftIndex } from "./videoLogic.ts";
import { ConfirmDialog, PromptDialog } from "../../shared/ui/Dialog.tsx";
import { IconButton } from "../../shared/ui/IconButton.tsx";
import { reorderMenuItems } from "../../shared/reorderLogic.ts";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { ICON_LG } from "../../shared/sizes.ts";

interface Props {
  editingId: string;
  onEdit: (sceneId: string | null) => void;
}

interface CardProps {
  scene: Scene;
  index: number;
  count: number;
  live: boolean;
  editing: boolean;
  tabbable: boolean;
  onFocusCard: (index: number) => void;
  onEdit: (sceneId: string | null) => void;
}

function SceneCard({ scene, index, count, live, editing, tabbable, onFocusCard, onEdit }: CardProps): ReactNode {
  const { state, online, send } = useCore();
  const [dialog, setDialog] = useState<"rename" | "remove" | null>(null);
  const tab = tabbable ? 0 : -1;

  const up = shiftIndex(index, count, -1);
  const down = shiftIndex(index, count, 1);
  const items: MenuItem[] = [
    { label: "Edit layers", icon: "layers", disabled: editing, onSelect: () => onEdit(scene.id) },
    { label: "Rename", icon: "edit", onSelect: () => setDialog("rename") },
    {
      label: "Use for Privacy",
      icon: "visibility_off",
      checked: state.privacy.sceneId === scene.id,
      onSelect: () => void send({ type: "setPrivacyScene", sceneId: state.privacy.sceneId === scene.id ? null : scene.id }),
    },
    {
      label: "Duplicate",
      icon: "content_copy",
      onSelect: () => void send({ type: "duplicateScene", scene: scene.id, name: `${scene.name} copy` }),
    },
    ...reorderMenuItems(up, down, (to) => void send({ type: "moveScene", scene: scene.id, index: to })),
    { kind: "separator" },
    { label: "Remove scene", icon: "delete", danger: true, disabled: count === 1, onSelect: () => setDialog("remove") },
  ];

  const key = index < 9 ? `F${index + 1}` : null;
  const icon = sceneIcon(scene, state.video.sources);

  return (
    <li className="scene-row" data-selected={live || editing}>
      <button
        type="button"
        className="scene-face"
        data-scene-face
        tabIndex={tab}
        aria-pressed={live}
        aria-keyshortcuts={key ?? undefined}
        disabled={!online}
        title={key ? `Take live (${key})` : "Take live"}
        onFocus={() => onFocusCard(index)}
        onClick={() => {
          onEdit(null);
          void send({ type: "setActiveScene", scene: scene.id });
        }}
      >
        <span className="scene-thumb" aria-hidden="true">
          <Icon name={icon} size={ICON_LG} />
        </span>
        <span className="scene-text">
          <span className="truncate scene-name">{scene.name}</span>
          <span className="caption">{sceneMeta(scene, live, editing)}</span>
        </span>
        {key && (
          <kbd aria-hidden="true" className="g-kbd">
            {key}
          </kbd>
        )}
      </button>
      <Menu label={`Options for scene ${scene.name}`} items={items} disabled={!online} tabIndex={tab} />
      {dialog === "rename" && (
        <PromptDialog
          title={`Rename ${scene.name}`}
          label="Scene name"
          initial={scene.name}
          submitLabel="Rename"
          onSubmit={(name) => name !== scene.name && void send({ type: "renameScene", scene: scene.id, name })}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === "remove" && (
        <ConfirmDialog
          title={`Remove ${scene.name}?`}
          message="The scene and its layers are deleted."
          confirmLabel="Remove scene"
          onConfirm={() => void send({ type: "removeScene", scene: scene.id })}
          onClose={() => setDialog(null)}
        />
      )}
    </li>
  );
}

export function ScenesPanel({ editingId, onEdit }: Props): ReactNode {
  const { state, online, send } = useCore();
  const { scenes, activeSceneId } = state.video;
  const [adding, setAdding] = useState(false);
  const [current, setCurrent] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const roving = Math.min(current, scenes.length - 1);

  // Arrow keys move between cards without taking a scene live; Enter or Space does that.
  const onKeyDown = (e: KeyboardEvent<HTMLUListElement>): void => {
    if (!(e.target instanceof HTMLElement) || !e.target.matches("[data-scene-face]")) return;
    const faces = [...(list.current?.querySelectorAll<HTMLElement>("[data-scene-face]") ?? [])];
    const index = faces.indexOf(e.target);
    const next =
      e.key === "ArrowRight" || e.key === "ArrowDown"
        ? index + 1
        : e.key === "ArrowLeft" || e.key === "ArrowUp"
          ? index - 1
          : e.key === "Home"
            ? 0
            : e.key === "End"
              ? faces.length - 1
              : null;
    if (next === null) return;
    e.preventDefault();
    faces[Math.min(faces.length - 1, Math.max(0, next))]?.focus();
  };

  return (
    <section className="video-scenes" aria-labelledby="scenes-h">
      <div className="video-colhead">
        <h2 className="g-h3" id="scenes-h">
          Scenes
        </h2>
        <IconButton icon="add" label="Add scene" variant="ghost" disabled={!online} onClick={() => setAdding(true)} />
      </div>
      <ul className="scene-list" ref={list} onKeyDown={onKeyDown}>
        {scenes.map((scene, index) => (
          <SceneCard
            key={scene.id}
            scene={scene}
            index={index}
            count={scenes.length}
            live={scene.id === activeSceneId}
            editing={scene.id === editingId}
            tabbable={index === roving}
            onFocusCard={setCurrent}
            onEdit={onEdit}
          />
        ))}
      </ul>
      {adding && (
        <PromptDialog
          title="Add scene"
          label="Scene name"
          submitLabel="Add"
          onSubmit={(name) => void send({ type: "addScene", name })}
          onClose={() => setAdding(false)}
        />
      )}
    </section>
  );
}
