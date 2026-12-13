import type { ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { Icon } from "../../shared/ui/Icon.tsx";
import { Menu } from "../../shared/ui/Menu.tsx";
import { useEffectDrag } from "./EffectDrag.tsx";
import { addCommand, addHint, addProblem, EFFECT_INFO, EFFECT_KINDS } from "./effectsLogic.ts";

/** The effects that can go on a channel. Drag one onto a channel, or use the menu of the item. */
export function EffectsPalette(): ReactNode {
  const { online, send, state } = useCore();
  const announce = useAnnounce();
  const { begin } = useEffectDrag();
  return (
    <section className="fx-palette" aria-label="Effects">
      <div className="fx-palette-head">
        <span className="mx-title">Effects</span>
        <span className="mx-caption">Drag one onto a channel, or use the add menu. Each channel holds up to 4.</span>
      </div>
      <ul className="fx-palette-list">
        {EFFECT_KINDS.map((kind) => {
          const info = EFFECT_INFO[kind];
          return (
            <li key={kind} className="fx-item" data-kind={kind}>
              <div className="fx-grab" title="Drag onto a channel" onPointerDown={(e) => begin({ type: "palette", kind }, e)}>
                <Icon name="drag_indicator" />
                <span className="fx-item-icon">
                  <Icon name={info.icon} size={20} />
                </span>
                <span className="fx-item-text">
                  <strong className="fx-item-name">{info.label}</strong>
                  <span className="fx-item-desc">{info.description}</span>
                  {info.note && <span className="fx-item-note">{info.note}</span>}
                </span>
              </div>
              <Menu
                label={`Add ${info.label} to a channel`}
                icon="add"
                disabled={!online}
                items={state.channels.map((c) => {
                  const problem = addProblem(state.channels, c.id, kind);
                  return {
                    label: c.name,
                    hint: problem ? addHint(problem) : undefined,
                    disabled: problem !== null,
                    onSelect: () => {
                      void send(addCommand(c.id, kind));
                      announce(`${info.label} added to ${c.name}`);
                    },
                  };
                })}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
