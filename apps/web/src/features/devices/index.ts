import { DevicesPanel } from "./Devices.tsx";
import { PRODUCT_NAME } from "../../generated/brand.ts";
import { defineFeature } from "../types.ts";
import "./devices.css";
import { devicesMock } from "./mock.ts";

export const devices = defineFeature({
  id: "devices",
  order: 5,
  views: [
    {
      id: "devices",
      label: "Devices",
      icon: "headphones",
      description: () => `Drag to set priority. ${PRODUCT_NAME} uses the highest one that is connected.`,
      component: DevicesPanel,
    },
  ],
  mock: devicesMock,
});
