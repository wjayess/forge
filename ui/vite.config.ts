import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// base "./": the page is served from forge's own forge:// (or http://forge.localhost) scheme.
export default defineConfig({
  base: "./",
  plugins: [react()],
  server: { port: 5173, strictPort: true },
  build: { outDir: "dist", emptyOutDir: true, target: "safari15" },
});
