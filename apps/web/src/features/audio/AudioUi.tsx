import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { loadControlStyle, saveControlStyle, type ControlStyle } from "./controlStyle.ts";

export interface AudioUi {
  controlStyle: ControlStyle;
  setControlStyle: (style: ControlStyle) => void;
  apps: { channelId: string | null } | null;
  openApps: (channelId: string | null) => void;
  closeApps: () => void;
}

const AudioUiContext = createContext<AudioUi | null>(null);

export function AudioUiProvider({ children }: { children: ReactNode }): ReactNode {
  const [controlStyle, setControlStyle] = useState<ControlStyle>(loadControlStyle);
  const [apps, setApps] = useState<AudioUi["apps"]>(null);
  useEffect(() => saveControlStyle(controlStyle), [controlStyle]);
  const value = useMemo<AudioUi>(
    () => ({ controlStyle, setControlStyle, apps, openApps: (channelId) => setApps({ channelId }), closeApps: () => setApps(null) }),
    [controlStyle, apps],
  );
  return <AudioUiContext.Provider value={value}>{children}</AudioUiContext.Provider>;
}

export function useAudioUi(): AudioUi {
  const ui = useContext(AudioUiContext);
  if (!ui) throw new Error("useAudioUi needs an AudioUiProvider");
  return ui;
}
