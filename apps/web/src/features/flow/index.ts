import { FlowView } from "./FlowView.tsx";
import { defineFeature } from "../types.ts";
import "./flow.css";

export const flow = defineFeature({
  id: "flow",
  order: 2,
  views: [
    {
      id: "flow",
      label: "Flow",
      icon: "account_tree",
      description: () => "Where every sound comes from and where it goes. Select a card to follow its path.",
      component: FlowView,
    },
  ],
});
