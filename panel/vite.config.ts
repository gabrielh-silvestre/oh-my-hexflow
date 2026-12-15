import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import path from "node:path";

const panelDir = fileURLToPath(new URL(".", import.meta.url));

export default defineConfig({
  root: path.join(panelDir, "web"),
  plugins: [react()],
  build: {
    outDir: path.join(panelDir, "dist"),
    emptyOutDir: true,
  },
});