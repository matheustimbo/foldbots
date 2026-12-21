import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "./theme/tokens.css";
import "./theme/app.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { FoldClient } from "./core/client.ts";
import { unavailableTransport, type Transport } from "./core/transport.ts";
import { App } from "./ui/App.tsx";
import { ClientContext } from "./ui/client-context.ts";

async function pickTransport(): Promise<Transport> {
  // Vite replaces MODE at build time, so every build but `--mode mock` drops the mock entirely.
  if (import.meta.env.MODE === "mock") {
    const { mockTransport } = await import("../mock/dev.ts");
    return mockTransport(new URLSearchParams(window.location.search));
  }
  return unavailableTransport;
}

const root = document.getElementById("root");
if (root === null) throw new Error("no #root element");
const client = new FoldClient(await pickTransport());
client.start();
createRoot(root).render(
  <StrictMode>
    <ClientContext value={client}>
      <App />
    </ClientContext>
  </StrictMode>,
);
