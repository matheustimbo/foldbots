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
import { httpDoor, oneTabAtATime, takeLink, type Door } from "./core/entry.ts";
import { clientKey } from "./core/key.ts";
import { webSocketTransport } from "./core/socket.ts";
import type { Transport } from "./core/transport.ts";
import { followDevice } from "./theme/theme.ts";
import { App, NoAddress } from "./ui/App.tsx";
import { ClientContext } from "./ui/client-context.ts";
import { deviceName } from "./ui/device.ts";

// Before anything else: the code is not to stay in the address, nor in the history.
const link = takeLink(window.location, window.history);

interface Service {
  readonly transport: Transport;
  readonly door: Door;
}

async function pickService(key: string): Promise<Service | null> {
  // Vite replaces MODE at build time, so every build but `--mode mock` drops the mock entirely.
  if (import.meta.env.MODE === "mock") {
    const { mockService } = await import("../mock/dev.ts");
    return mockService(new URLSearchParams(window.location.search), key);
  }
  const served = document.querySelector<HTMLMetaElement>('meta[name="foldbots-service"]')?.content;
  const address = serviceAddress([served, import.meta.env.VITE_FOLDBOTS_SERVICE_URL], window.location.href);
  return address === null ? null : { transport: webSocketTransport(address, key), door: httpDoor(address) };
}

followDevice();
const root = document.getElementById("root");
if (root === null) throw new Error("no #root element");
const key = clientKey(() => window.localStorage);
const service = await pickService(key);
const client = service && new FoldClient(service.transport, { entry: { door: service.door, key, name: deviceName(navigator), link, inTurn: oneTabAtATime } });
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
