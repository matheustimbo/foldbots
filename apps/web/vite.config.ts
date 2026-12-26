import { availableParallelism } from "node:os";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

function testWorkers(): number {
  const value = process.env.FOLDBOTS_VITEST_WORKERS;
  if (value === undefined) return Math.min(availableParallelism(), 6);
  const workers = Number(value);
  if (!/^\d+$/.test(value) || !Number.isSafeInteger(workers) || workers < 1) {
    throw new Error("FOLDBOTS_VITEST_WORKERS must be a positive integer");
  }
  return workers;
}

/**
 * Fails every build but `--mode mock` when a module under mock/ ships in it, whatever its code
 * was renamed to. It reads the output's module graph, after tree shaking.
 */
function noMockInProduction(): Plugin {
  let mode = "";
  return {
    name: "foldbots:no-mock-in-production",
    apply: "build",
    configResolved(config) {
      mode = config.mode;
    },
    generateBundle(_, bundle) {
      if (mode === "mock") return;
      const chunks = Object.values(bundle).flatMap((out) => (out.type === "chunk" ? [out] : []));
      // The entry is index.html, beside mock/. Its id is resolved the way every other id is.
      const entry = chunks.find((c) => c.isEntry)?.facadeModuleId;
      if (!entry?.endsWith("/index.html")) return this.error(`unexpected entry ${String(entry)}`);
      const mockDir = entry.replace(/index\.html$/, "mock/");
      const shipped = chunks.flatMap((c) => Object.entries(c.modules).flatMap(([id, m]) => (m.renderedLength > 0 ? [id] : [])));
      const mock = shipped.filter((id) => id.startsWith(mockDir));
      if (mock.length > 0) this.error(`the ${mode} build carries the mock: ${mock.join(", ")}`);
    },
  };
}

// `--mode mock` (pnpm dev, pnpm build:mock) runs the app on the in-memory service in mock/.
// Every other mode ships without it: src/main.tsx imports it behind a check that Vite resolves
// at build time, and the build fails if any of it ships.
export default defineConfig({
  plugins: [react(), noMockInProduction()],
  // packages/foldies keeps its own React for its tests: the app's one React must serve both.
  resolve: { dedupe: ["react", "react-dom"] },
  test: {
    maxWorkers: testWorkers(),
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
    // The first screen that a file draws takes seconds on a loaded machine. This only has to end a test that hangs.
    testTimeout: 30_000,
    // The stylesheet's text, for the test that no face of the app animates on its own.
    css: { include: [/\/theme\/app\.css/] },
  },
});
