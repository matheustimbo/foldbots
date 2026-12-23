// Who this client is to the service. The service gives a key one `clientId`, on every connection.
// It is an identity, not a login. The login is a cookie that all the tabs of a browser share and that is
// good only beside the key it was given for: two keys in one browser would shut one of its tabs out.
import { CLIENT_KEY_MAX, CLIENT_KEY_MIN } from "@foldbots/client-contract";

/** What the contract takes: 128 random bits or more in base64url. */
const SHAPE = new RegExp(`^[A-Za-z0-9_-]{${CLIENT_KEY_MIN},${CLIENT_KEY_MAX}}$`);
const isKey = (kept: unknown): kept is string => typeof kept === "string" && SHAPE.test(kept);

/** How long the page waits for the browser before it goes on with a key of its own. */
export const KEY_WAIT_MS = 15_000;
const TURN_MS = 1_000;

/** What all the tabs of a browser keep together. */
export interface KeyStore {
  /** Gives the key it keeps. With none, it keeps `offered` first. No other tab comes between the two. */
  settle(offered: string): Promise<string>;
}

export interface BrowserKey {
  readonly key: string;
  /** False when the browser kept nothing: the key is of this page alone, and gone with it. */
  readonly kept: boolean;
}

/** The one key of this browser, whichever tab drew it. `before`: the one an older build kept, which goes on. */
export async function browserKey(store: KeyStore, before: () => string | null = () => null): Promise<BrowserKey> {
  const own = keptBefore(before) ?? drawn();
  let turns: ReturnType<typeof setInterval> | undefined;
  const never = new Promise<never>((_, reject) => {
    let left = KEY_WAIT_MS / TURN_MS;
    // In turns, for a page may stand still (a phone put away) and hear its timers before the browser's answer.
    // However long that was, it is one turn.
    turns = setInterval(() => {
      if (--left === 0) reject(new Error("the browser never answered"));
    }, TURN_MS);
  });
  try {
    return { key: await Promise.race([store.settle(own), never]), kept: true };
  } catch {
    return { key: own, kept: false }; // a browser may refuse storage, or have none left
  } finally {
    clearInterval(turns);
  }
}

const drawn = () => Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) => byte.toString(16).padStart(2, "0")).join("");

function keptBefore(before: () => string | null): string | null {
  try {
    const key = before();
    return isKey(key) ? key : null;
  } catch {
    return null;
  }
}

/**
 * In IndexedDB, where one transaction reads and writes, and those of other tabs wait for it. `localStorage` has no
 * such step, and the browser's locks do not give it one: a tab may read there what another replaced before it let go.
 */
export const keyInBrowser: KeyStore = {
  settle: (offered) =>
    new Promise((resolve, reject) => {
      const opening = indexedDB.open("foldbots", 1);
      opening.onupgradeneeded = () => opening.result.createObjectStore("key");
      opening.onerror = () => reject(opening.error ?? new Error("not opened"));
      opening.onsuccess = () => {
        const db = opening.result;
        const turn = db.transaction("key", "readwrite", { durability: "strict" });
        const keys = turn.objectStore("key");
        const reading = keys.get("own") as IDBRequest<unknown>;
        let key = offered;
        reading.onsuccess = () => {
          if (isKey(reading.result)) key = reading.result;
          else keys.put(offered, "own");
        };
        // Only now is it kept: what was written may still be undone before.
        turn.oncomplete = () => {
          db.close();
          resolve(key);
        };
        turn.onabort = () => {
          db.close();
          reject(turn.error ?? new Error("not kept"));
        };
      };
    }),
};
