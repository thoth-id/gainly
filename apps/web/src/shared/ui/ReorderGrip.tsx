import { Icon } from "./Icon.tsx";
import { useId, type ReactNode } from "react";
import type { GripProps } from "../hooks/useReorder.ts";
import { ICON_SM } from "../sizes.ts";

interface ReorderGripProps {
  name: string;
  props: GripProps;
  editable?: boolean;
  children?: ReactNode;
}

export function ReorderGrip({ name, props, editable = false, children }: ReorderGripProps): ReactNode {
  const hintId = useId();
  return (
    <>
      <button
        type="button"
        className={children ? "reorder-grip reorder-grip-icon" : "reorder-grip"}
        aria-label={editable ? `Edit or reorder ${name}` : `Reorder ${name}`}
        aria-describedby={editable ? hintId : undefined}
        title={editable ? "Click to edit, drag to reorder" : "Drag to reorder, or press Space and use the arrow keys"}
        {...props}
      >
        {children ?? <Icon name="drag_indicator" size={ICON_SM} />}
      </button>
      {editable && (
        <span id={hintId} className="sr-only">
          Press Enter to edit, or Space and the arrow keys to reorder.
        </span>
      )}
    </>
  );
}
