import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  root: "ui",
  plugins: [react()],
  clearScreen: false,
  server: { port: 5183, strictPort: true },
  build: { outDir: "../dist", emptyOutDir: true, target: ["es2022", "safari16"] },
  test: { environment: "jsdom" },
});
