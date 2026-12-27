/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/setupTests.ts"],
    globals: true,
    // Solo theme.test.ts lee el CSS de verdad (con ?raw); en el resto se ignora.
    css: { include: [/theme\.css\?raw/] },
  },
});
