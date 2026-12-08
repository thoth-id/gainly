import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { PRODUCT_NAME } from "./src/generated/brand.ts";

const productTitle: Plugin = {
  name: "product-title",
  transformIndexHtml: (html) => html.replace("%PRODUCT_NAME%", PRODUCT_NAME),
};

const CORE = "http://127.0.0.1:47811";

export default defineConfig({
  plugins: [react(), productTitle],
  server: {
    proxy: {
      "/api": { target: CORE, ws: true, changeOrigin: false },
      "/icons": { target: CORE, changeOrigin: false },
    },
  },
});
