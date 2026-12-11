/// <reference types="vitest/config" />
import { fileURLToPath, URL } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

// `tauri.conf.json` points `devUrl` at this port by number, so it is fixed and strict.
const DEV_SERVER_PORT = 5173;

const INLINE_REFRESH_PREAMBLE =
  /<script type="module">\s*import \{ injectIntoGlobalHook \}[\s\S]*?<\/script>/;

/**
 * `tauri dev` serves this page under `devCsp`, whose `script-src 'self'` blocks the inline
 * Fast Refresh preamble the React plugin writes into index.html. The preamble is imported
 * as a module from `main.tsx` instead (`@vitejs/plugin-react/preamble`), and the inline
 * copy is removed here, so development runs under the same no-inline-script rule as a
 * release build.
 */
function externalRefreshPreamble(): Plugin {
  return {
    name: "homedeck:external-refresh-preamble",
    apply: "serve",
    transformIndexHtml: {
      order: "post",
      handler: (html) => html.replace(INLINE_REFRESH_PREAMBLE, ""),
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), externalRefreshPreamble()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
  clearScreen: false,
  server: {
    port: DEV_SERVER_PORT,
    strictPort: true,
  },
  envPrefix: ["VITE_", "TAURI_"],
  build: {
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome111" : "safari16",
    minify: !process.env.TAURI_ENV_DEBUG,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    // The production CSP has no `data:` in `font-src`, so a font Vite inlined as a data
    // URL would be blocked. Every asset stays a file.
    assetsInlineLimit: 0,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    // Stylesheets are not applied in tests; only `?raw` reads of the module look are let
    // through, so a test can check its palettes as text.
    css: { include: [/transcribe\.css/] },
    // One isolated worker per file, all at once, starved each other on a machine that was
    // also compiling: tests timed out at the 5 s default in a different file each run.
    // Half the cores and a 20 s ceiling remove the starvation; no expectation changes.
    maxWorkers: "50%",
    testTimeout: 20_000,
  },
});
