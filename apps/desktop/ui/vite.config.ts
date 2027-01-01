import { resolve } from "node:path";
import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  build: {
    // WebView2, and the oldest macOS that Eclipse supports.
    target: ["chrome120", "safari16.4"],
    // The content security policy allows neither data addresses nor inline code.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    rollupOptions: { input: [resolve(import.meta.dirname, "index.html"), resolve(import.meta.dirname, "settings.html")] }
  }
});
