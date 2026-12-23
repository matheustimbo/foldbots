import "@fontsource/bricolage-grotesque/800.css";
import "@fontsource/figtree/400.css";
import "@fontsource/figtree/600.css";
import "@fontsource-variable/geist-mono";
import "./theme/tokens.css";
import "./theme/app.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { serviceAddress } from "./core/address.ts";
import { FoldClient } from "./core/client.ts";
import { clientKey } from "./core/key.ts";
import { webSocketTransport } from "./core/socket.ts";
import type { Transport } from "./core/transport.ts";
import { followDevice } from "./theme/theme.ts";
import { App, NoAddress } from "./ui/App.tsx";
import { ClientContext } from "./ui/client-context.ts";

async function pickTransport(): Promise<Transport | null> {
  // Vite replaces MODE at build time, so every build but `--mode mock` drops the mock entirely.
  if (import.meta.env.MODE === "mock") {
    const { mockTransport } = await import("../mock/dev.ts");
    return mockTransport(new URLSearchParams(window.location.search));
  }
  const served = document.querySelector<HTMLMetaElement>('meta[name="foldbots-service"]')?.content;
  const address = serviceAddress([served, import.meta.env.VITE_FOLDBOTS_SERVICE_URL], window.location.href);
  return address === null ? null : webSocketTransport(address, clientKey(() => window.localStorage));
}

followDevice();
const root = document.getElementById("root");
if (root === null) throw new Error("no #root element");
const transport = await pickTransport();
const client = transport && new FoldClient(transport);
client?.start();
createRoot(root).render(
  <StrictMode>
    {client === null ? (
      <NoAddress />
    ) : (
      <ClientContext value={client}>
        <App />
      </ClientContext>
    )}
  </StrictMode>,
);
