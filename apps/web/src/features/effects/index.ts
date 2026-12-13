import { defineFeature } from "../types.ts";
import "./effects.css";
import { effectsMock } from "./mock.ts";

export const effects = defineFeature({
  id: "effects",
  order: 8,
  mock: effectsMock,
});
