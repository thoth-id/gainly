import { useId, useState, type FormEvent, type ReactNode } from "react";
import { editChanges, nameProblem, type EditChanges } from "../editLogic.ts";
import type { Appearance, GlyphId } from "@app/client";
import { ICON_XL } from "../sizes.ts";
import { Dialog } from "./Dialog.tsx";
import { AppearancePicker } from "./IconPicker.tsx";
import { Glyph } from "./IconMark.tsx";
import { Button } from "./Button.tsx";

interface EditDialogProps {
  name: string;
  /** Mixes have no rename command, so their name is shown as text. */
  nameEditable: boolean;
  /** System, Alerts and Soundboard keep their icon. */
  iconEditable?: boolean;
  defaultIconLabel?: string;
  onReset?: () => void;
  appearance: Appearance;
  fallback: GlyphId;
  onSave: (changes: EditChanges) => void;
  onClose: () => void;
}

export function EditDialog({ name, nameEditable, iconEditable = true, defaultIconLabel, onReset, appearance, fallback, onSave, onClose }: EditDialogProps): ReactNode {
  const [draftName, setDraftName] = useState(name);
  const [draftAppearance, setDraftAppearance] = useState<Appearance>(appearance);
  const formId = useId();
  const errorId = useId();
  const problem = nameEditable ? nameProblem(draftName) : null;
  const changes = editChanges({ name, appearance }, { name: draftName, appearance: draftAppearance }, nameEditable);
  const changed = changes.name !== null || changes.appearance !== null;
  const noun = defaultIconLabel !== undefined ? "device" : nameEditable || !iconEditable ? "channel" : "mix";

  const submit = (e: FormEvent<HTMLFormElement>): void => {
    e.preventDefault();
    if (problem || !changed) return;
    onSave(changes);
    onClose();
  };

  return (
    <Dialog
      title={`Edit ${noun}`}
      description={noun === "device" ? undefined : "The Stream Deck key shows the same icon."}
      onClose={onClose}
      footer={
        <>
          {onReset && (
            <Button
              className="dlg-reset"
              disabled={appearance.icon === null}
              onClick={() => {
                onReset();
                onClose();
              }}
            >
              Reset to automatic
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" form={formId} variant="primary" disabled={problem !== null || !changed}>
            Save
          </Button>
        </>
      }
    >
      <form id={formId} className="edit-form" onSubmit={submit} method="dialog">
        <div className="edit-head">
          <span className="edit-preview" aria-hidden="true">
            <Glyph glyph={draftAppearance.icon ?? fallback} size={ICON_XL} />
          </span>
          {nameEditable ? (
            <div className="g-field edit-name">
              <label className="g-label" htmlFor={`${formId}-name`}>
                Name
              </label>
              <input
                id={`${formId}-name`}
                className="g-input"
                autoFocus
                value={draftName}
                autoComplete="off"
                aria-invalid={problem !== null}
                aria-describedby={problem ? errorId : undefined}
                onFocus={(e) => e.currentTarget.select()}
                onChange={(e) => setDraftName(e.target.value)}
              />
              {problem && (
                <span id={errorId} className="g-error">
                  {problem}
                </span>
              )}
            </div>
          ) : (
            <p className="edit-name-text">{name}</p>
          )}
        </div>
        {iconEditable && <AppearancePicker value={draftAppearance} fallback={fallback} defaultIconLabel={defaultIconLabel} onChange={setDraftAppearance} />}
      </form>
    </Dialog>
  );
}
