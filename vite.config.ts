import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { loadEnv } from "vite";
import { defineConfig } from "vitest/config";
import { readServerAddress } from "./src/connect/server_address.ts";

const src = (to: string) => path.resolve(import.meta.dirname, "src", to);

/** From `.env` or the shell. The tests answer for their own server. */
function serverUrl(mode: string): string {
  return mode === "test"
    ? "https://agento.example.com"
    : readServerAddress(
        loadEnv(mode, import.meta.dirname, "VITE_").VITE_SERVER_URL
      );
}

export default defineConfig(({ mode }) => ({
  define: {
    "import.meta.env.VITE_SERVER_URL": JSON.stringify(serverUrl(mode)),
  },
  plugins: [react(), tailwindcss()],

  // Vite clears the terminal, and with it the errors of the Rust side.
  clearScreen: false,
  server: {
    // The address `tauri.conf.json` opens.
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
    // While developing, the screens call the API through here. The server
    // sees no browser origin, the same as from a tool like curl.
    proxy: {
      "/voice/live": {
        target: serverUrl(mode),
        changeOrigin: true,
        ws: true,
        // A voice conversation opens only for an origin the server knows.
        configure: (proxy) => {
          proxy.on("proxyReqWs", (request) =>
            request.setHeader("origin", serverUrl(mode))
          );
        },
      },
      "/api/": {
        target: serverUrl(mode),
        changeOrigin: true,
        configure: (proxy) => {
          proxy.on("proxyReq", (request) => request.removeHeader("origin"));
        },
      },
    },
  },
  build: {
    // The web views of Windows, macOS and Linux that Tauri uses.
    target: ["chrome111", "safari16.4"],
    chunkSizeWarningLimit: 1500,
    rolldownOptions: {
      // The window, the panel of the tray, and the sign of a screen control session.
      input: ["index.html", "tray.html", "sign.html"],
    },
  },

  resolve: {
    alias: [
      { find: "@", replacement: src(".") },
      // What the screens of the site import (see scripts/sync_site.mjs).
      { find: "~/lib/passkey", replacement: src("overrides/passkey.ts") },
      {
        find: "~/lib/voice_ticket",
        replacement: src("overrides/voice_ticket.ts"),
      },
      {
        find: "~/lib/screen_control",
        replacement: src("overrides/screen_control.ts"),
      },
      {
        find: "@adonisjs/transmit-client",
        replacement: src("overrides/transmit_client.ts"),
      },
      {
        find: "@adonisjs/inertia/helpers",
        replacement: src("overrides/inertia_helpers.ts"),
      },
      { find: "@generated/registry", replacement: src("site/registry.ts") },
      { find: "~", replacement: src("site/inertia") },
      { find: "#theme", replacement: src("site/theme") },
    ].map(({ find, replacement }) => ({
      find: new RegExp(`^${find}(?=/|$)`),
      replacement,
    })),
  },

  test: { include: ["tests/**/*.test.ts"], environment: "happy-dom" },
}));
