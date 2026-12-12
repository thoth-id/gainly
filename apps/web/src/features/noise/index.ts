import { defineFeature } from "../types.ts";
import "./noise.css";
import { noiseMock } from "./mock.ts";

export const noise = defineFeature({
  id: "noise",
  order: 8,
  mock: noiseMock,
});
