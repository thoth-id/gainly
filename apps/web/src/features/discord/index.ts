import { defineFeature } from "../types.ts";
import "./discord.css";
import { discordMock } from "./mock.ts";

export const discord = defineFeature({
  id: "discord",
  order: 7,
  mock: discordMock,
});
