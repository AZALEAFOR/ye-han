/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri expects a fixed port in dev and a relative, self-contained build.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  base: "./",
  server: {
    port: 1420, strictPort: true, host: "127.0.0.1",
    // Cargo rewrites thousands of locked files in target/; watching them kills the dev server.
    watch: { ignored: ["**/target/**", "**/crates/**", "**/src-tauri/**", "**/tools/**", "**/docs/**", "**/release/**"] },
  },
  build: {
    target: "es2022",
    outDir: "dist",
    assetsInlineLimit: 0,
    sourcemap: false,
  },
  test: {
    environment: "jsdom",
    include: ["tests/ui/**/*.spec.ts", "tests/ui/**/*.spec.tsx"],
  },
});
