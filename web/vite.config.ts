import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";

// One file with everything in it, so it opens without a server.
export default defineConfig({
  plugins: [react(), viteSingleFile()],
  build: { outDir: "../target/web", emptyOutDir: true, target: "es2022" },
  server: { fs: { allow: [".."] } },
});
