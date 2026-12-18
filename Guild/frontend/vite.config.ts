// The page is served beneath whatever path Diverge exposes the tool's
// frontend at, so every asset is referred to relatively.
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  base: "./",
  plugins: [react()],
  build: { outDir: "dist", emptyOutDir: true, assetsDir: "assets", sourcemap: false },
});
