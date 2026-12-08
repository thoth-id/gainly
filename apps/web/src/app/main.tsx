import "../vendor/grid.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import "../tokens.css";
import "../base.css";
import "../utilities.css";
import "../shared/ui/ui.css";
import "../shared/ui/controls.css";
import "./shell.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App.tsx";
import type { SocketFactory } from "@app/client";
import { realSocketFactory } from "../core/client.ts";
import "../shared/ui/dialogs.css";
import "../shared/ui/editDialog.css";
import "../shared/ui/menu.css";
import "../shared/devMode.css";
import { isTextEditable } from "../shared/menuLogic.ts";

// The app has its own menus; the browser one stays only where text can be edited.
document.addEventListener("contextmenu", (e) => {
  if (!isTextEditable(e.target as HTMLElement)) e.preventDefault();
});

async function pickFactory(): Promise<SocketFactory> {
  if (new URLSearchParams(location.search).has("mock")) {
    const { mockSocketFactory } = await import("../mock/mockSocket.ts");
    return mockSocketFactory();
  }
  return realSocketFactory();
}

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");
pickFactory().then((factory) => {
  createRoot(root).render(
    <StrictMode>
      <App factory={factory} />
    </StrictMode>,
  );
});
