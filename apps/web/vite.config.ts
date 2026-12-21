import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// `--mode mock` (pnpm dev, pnpm build:mock) runs the app on the in-memory service in mock/.
// Every other mode ships without it: src/main.tsx imports it behind a check that Vite resolves
// at build time.
export default defineConfig({
  plugins: [react()],
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
    setupFiles: ["src/test-setup.ts"],
  },
});
