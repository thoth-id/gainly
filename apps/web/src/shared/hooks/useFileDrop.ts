import { useState, type DragEvent } from "react";

interface FileDropOptions {
  enabled?: boolean;
  /** Keep a drop zone inside another one from also reacting. */
  stopPropagation?: boolean;
  onFiles: (files: File[]) => void;
}

interface FileDrop {
  over: boolean;
  props: {
    onDragEnter: (e: DragEvent<HTMLElement>) => void;
    onDragOver: (e: DragEvent<HTMLElement>) => void;
    onDragLeave: (e: DragEvent<HTMLElement>) => void;
    onDrop: (e: DragEvent<HTMLElement>) => void;
  };
}

export function useFileDrop({ enabled = true, stopPropagation = false, onFiles }: FileDropOptions): FileDrop {
  const [over, setOver] = useState(false);
  const hasFiles = (e: DragEvent): boolean => enabled && e.dataTransfer.types.includes("Files");
  const claim = (e: DragEvent): void => {
    e.preventDefault();
    if (stopPropagation) e.stopPropagation();
  };
  return {
    over,
    props: {
      onDragEnter: (e) => {
        if (!hasFiles(e)) return;
        claim(e);
        setOver(true);
      },
      onDragOver: (e) => {
        if (!hasFiles(e)) return;
        claim(e);
        e.dataTransfer.dropEffect = "copy";
        setOver(true);
      },
      onDragLeave: (e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false);
      },
      onDrop: (e) => {
        if (!hasFiles(e)) return;
        claim(e);
        setOver(false);
        onFiles([...e.dataTransfer.files]);
      },
    },
  };
}
