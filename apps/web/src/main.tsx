import "@fontsource/bricolage-grotesque/800.css";
import "@fontsource/figtree/400.css";
import "@fontsource/figtree/600.css";
import "@fontsource-variable/geist-mono";
import "./theme/tokens.css";
import "./theme/app.css";
import "./theme/new-bot.css";
import "./theme/update.css";
import "./theme/look.css";
import "./theme/channel.css";
import { UpdateRunId } from "@foldbots/client-contract";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { serviceAddress } from "./core/address.ts";
import { FoldClient } from "./core/client.ts";
import { readRemoved, type RemovedDevice } from "./core/devices.ts";
import { httpDoor, oneTabAtATime, takeLink, type Door, type Link } from "./core/entry.ts";
import { browserKey, keyInBrowser, type BrowserKey } from "./core/key.ts";
import { webSocketTransport } from "./core/socket.ts";
import type { Transport } from "./core/transport.ts";
import { followDevice } from "./theme/theme.ts";
import { takeArrival } from "./ui/arrival.ts";
import { App, NoAddress, Starting } from "./ui/App.tsx";
import { ClientContext } from "./ui/client-context.ts";
import { deviceName } from "./ui/device.ts";

interface Service {
  readonly transport: Transport;
  readonly door: Door;
  readonly own: BrowserKey;
  /** By which a browser reaches the service. */
  readonly origin: string;
}

async function pickService(own: BrowserKey): Promise<Service | null> {
  // Vite replaces MODE at build time, so every build but `--mode mock` drops the mock entirely.
  if (import.meta.env.MODE === "mock") {
    const { mockService } = await import("../mock/dev.ts");
    return mockService(new URLSearchParams(window.location.search), own);
  }
  const served = document.querySelector<HTMLMetaElement>('meta[name="foldbots-service"]')?.content;
  const address = serviceAddress([served, import.meta.env.VITE_FOLDBOTS_SERVICE_URL], window.location.href);
  return address === null ? null : { transport: webSocketTransport(address, own.key), door: httpDoor(address), own, origin: new URL(address.replace(/^ws/, "http")).origin };
}

const REMOVED = "foldbots.removedDevices";
/** What the client noted of the devices it removed. A browser that keeps nothing forgets it with the page. */
const removed = {
  read: (): readonly RemovedDevice[] => {
    try {
      return readRemoved(localStorage.getItem(REMOVED));
    } catch {
      return [];
    }
  },
  write: (devices: readonly RemovedDevice[]) => {
    try {
      if (devices.length === 0) localStorage.removeItem(REMOVED);
      else localStorage.setItem(REMOVED, JSON.stringify(devices));
    } catch {
      // Kept for this visit only.
    }
  },
  watch: (changed: () => void) => {
    window.addEventListener("storage", ({ key }) => {
      if (key === REMOVED || key === null) changed();
    });
  },
};

/** What is being made. A browser that keeps nothing forgets it with the page. */
const keptAs = (key: string) => ({
  read: (): string | null => {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  },
  write: (kept: string | null) => {
    try {
      if (kept === null) localStorage.removeItem(key);
      else localStorage.setItem(key, kept);
    } catch {
      // Kept for this visit only.
    }
  },
});
const newBot = keptAs("foldbots.newBot");
const newChannel = keptAs("foldbots.newChannel");

const UPDATES_SEEN = "foldbots.seenUpdates";
/** The updates whose end the owner saw, so each is told once. A browser that keeps nothing tells it on each visit. */
const update = {
  arrived: takeArrival(),
  read: (): readonly UpdateRunId[] => {
    try {
      const kept: unknown = JSON.parse(localStorage.getItem(UPDATES_SEEN) ?? "[]");
      return Array.isArray(kept) ? kept.filter((id) => typeof id === "string").map((id) => UpdateRunId(id)) : [];
    } catch {
      return [];
    }
  },
  write: (seen: readonly UpdateRunId[]) => {
    try {
      localStorage.setItem(UPDATES_SEEN, JSON.stringify(seen));
    } catch {
      // Kept for this visit only.
    }
  },
};

/** The link goes to the client alone, which forgets it: a name for it out here would hold it as long as the page. */
async function newClient(link: Link | null): Promise<FoldClient | null> {
  const service = await pickService(await browserKey(keyInBrowser, () => window.localStorage.getItem("foldbots.key")));
  return service && new FoldClient(service.transport, { origin: service.origin, removed, newBot, newChannel, update, entry: { door: service.door, ...service.own, name: deviceName(navigator), link, inTurn: oneTabAtATime } });
}

// Before anything else: the code is not to stay in the address, nor in the history.
const making = newClient(takeLink(window.location, window.history));
followDevice();
const element = document.getElementById("root");
if (element === null) throw new Error("no #root element");
const root = createRoot(element);
root.render(<Starting />);
const client = await making;
client?.start();
root.render(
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
