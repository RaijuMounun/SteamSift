// SvelteKit 3 takes its configuration here; `svelte.config.js` is no longer used.
// SPA mode for Tauri: there is no Node server, so adapter-static with an index.html fallback.
// See https://v2.tauri.app/start/frontend/sveltekit/
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [
    await sveltekit({
      preprocess: vitePreprocess(),
      compilerOptions: {
        // Runes mode everywhere: Svelte 4 syntax (`export let`, `$:`) is a compile error.
        runes: true,
      },
      adapter: adapter({ fallback: "index.html" }),
      // Keep the familiar `$lib` alias (SvelteKit 3 defaults to `#lib` subpath imports).
      alias: { $lib: "src/lib" },
    }),
  ],

  // Vite options for Tauri, applied in `tauri dev` and `tauri build`:
  // 1. don't hide Rust errors
  clearScreen: false,
  // 2. Tauri expects a fixed port; fail if it is taken
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    // 3. don't watch the Rust side
    watch: { ignored: ["**/src-tauri/**", "**/target/**", "**/crates/**"] },
  },
}));
