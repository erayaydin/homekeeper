import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [tailwindcss(), svelte()],
  resolve: {
    alias: {
      $lib: "/src/lib",
    },
  },
  // Keep Tauri's own output visible, and use the port tauri.conf.json expects.
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
});
