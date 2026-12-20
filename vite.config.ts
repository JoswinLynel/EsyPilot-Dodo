import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Two pages: the main window and Dodo's window. The agent cursor is a native window drawn by Rust.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1430, strictPort: true },
  build: { rollupOptions: { input: { main: "index.html", dodo: "dodo.html" } } },
});
