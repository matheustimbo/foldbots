// The service's door in memory: `POST /pair` and `POST /session` as the contract says them
// (crates/client-contract/src/entry.rs), read and written with the contract's own codec.
import {
  ClientId,
  decodePairRequest,
  decodeSessionRequest,
  encodeEntryRefused,
  encodePairAnswer,
  isBlank,
  type EntryRefusal,
} from "@foldbots/client-contract";
import type { Door, DoorAnswer } from "../src/core/entry.ts";

/** A code of the right shape that is plainly nobody's. */
export const MOCK_CODE = "C".repeat(22);

type Gone = "deviceRemoved" | "deviceExpired";
type Path = "/session" | "/pair";

interface MockLink {
  over: boolean;
  /** The device it let in. */
  used: { readonly key: string; device: MockDevice } | null;
}

interface MockDevice {
  readonly key: string;
  standing: "in" | Gone;
}

const STATUS: Readonly<Record<string, number>> = {
  linkUnknown: 404,
  linkUsed: 410,
  linkExpired: 410,
  tooManyDevices: 409,
  tooManyAttempts: 429,
  invalid: 400,
  notPaired: 401,
  deviceRemoved: 401,
  deviceExpired: 401,
};

const refuse = (reason: EntryRefusal): DoorAnswer => ({ status: typeof reason === "string" ? (STATUS[reason] ?? 400) : 400, body: JSON.stringify(encodeEntryRefused({ reason })) });

/** A browser: the cookie it holds is out of reach of the page, and shared by its tabs. */
export interface MockBrowser extends Door {
  /** What arrived at the service from it, in order. */
  readonly asked: readonly { readonly path: Path; readonly body: string }[];
  readonly holdsCookie: boolean;
}

export class MockDoor {
  readonly #links = new Map<string, MockLink>();
  /** By the token in the cookie. */
  readonly #devices = new Map<string, MockDevice>();
  readonly #next: { readonly path: Path; readonly run: (serve: () => DoorAnswer) => Promise<DoorAnswer> }[] = [];
  #tokens = 0;
  #always: ((path: Path) => DoorAnswer | null) | null = null;
  /** The space has as many devices as it takes. */
  full = false;
  /** Ten wrong codes came in the last minute. */
  guessed = false;

  /** Opens a link, as the computer's command does. The one before ends, and one that was used still answers a repeat. */
  link(code = MOCK_CODE): string {
    for (const link of this.#links.values()) if (link.used === null) link.over = true;
    this.#links.set(code, { over: false, used: null });
    return code;
  }

  /** The time of every link is over. */
  endLinks(): void {
    for (const link of this.#links.values()) link.over = true;
  }

  /** The service starts again: its links were in its memory alone. */
  restart(): void {
    this.#links.clear();
  }

  /** Every device leaves. */
  leave(why: Gone): void {
    for (const device of this.#devices.values()) device.standing = why;
  }

  /** The devices authorised now. */
  get devices(): number {
    return new Set([...this.#devices.values()].filter((d) => d.standing === "in")).size;
  }

  /** Every request is answered with this, or by none when it is null. Without an argument, by the door again. */
  answersOnly(answer?: DoorAnswer | null): void {
    this.#always = answer === undefined ? null : () => answer;
  }

  /** The next request of a path is served, and its answer lost. */
  loseNext(path: Path): void {
    this.#next.push({
      path,
      run: (serve) => {
        serve();
        return Promise.reject(new TypeError("mock: the answer was lost"));
      },
    });
  }

  /** The next request of a path is served now, and its answer waits for the function this returns. */
  holdNext(path: Path): () => void {
    const { promise, resolve } = Promise.withResolvers<undefined>();
    this.#next.push({
      path,
      run: async (serve) => {
        const answer = serve();
        await promise;
        return answer;
      },
    });
    return () => resolve(undefined);
  }

  /** `key`: the browser is authorised already, with this key. */
  browser(key?: string): MockBrowser {
    let cookie = key === undefined ? null : this.#credential({ key, standing: "in" });
    const asked: { path: Path; body: string }[] = [];
    return {
      asked,
      get holdsCookie() {
        return cookie !== null;
      },
      post: async (path, body, signal) => {
        await Promise.resolve();
        signal.throwIfAborted();
        asked.push({ path, body });
        // The cookie is the browser's once the answer reached it, and a page that left has none coming.
        const given: { token: string | null } = { token: null };
        const serve = (): DoorAnswer => {
          if (this.#always !== null) {
            const answer = this.#always(path);
            if (answer === null) throw new TypeError("mock: no answer");
            return answer;
          }
          if (path === "/session") return this.#session(body, cookie);
          const { answer, token } = this.#pair(body);
          given.token = token;
          return answer;
        };
        const at = this.#next.findIndex((n) => n.path === path);
        const [special] = at < 0 ? [] : this.#next.splice(at, 1);
        const answer = await Promise.race([
          special === undefined ? Promise.resolve().then(serve) : special.run(serve),
          new Promise<never>((_, reject) => signal.addEventListener("abort", () => reject(new DOMException("given up", "AbortError")), { once: true })),
        ]);
        cookie = given.token ?? cookie;
        return answer;
      },
    };
  }

  #credential(device: MockDevice): string {
    const token = `cookie-${++this.#tokens}`;
    this.#devices.set(token, device);
    return token;
  }

  #session(body: string, cookie: string | null): DoorAnswer {
    let key: string;
    try {
      ({ key } = decodeSessionRequest(body));
    } catch {
      return refuse("invalid");
    }
    const device = cookie === null ? undefined : this.#devices.get(cookie);
    if (device === undefined || device.key !== key) return refuse("notPaired");
    return device.standing === "in" ? { status: 204, body: "" } : refuse(device.standing);
  }

  #pair(body: string): { answer: DoorAnswer; token: string | null } {
    const no = (reason: EntryRefusal) => ({ answer: refuse(reason), token: null });
    let asks;
    try {
      asks = decodePairRequest(body);
    } catch {
      return no("invalid");
    }
    if (isBlank(asks.name)) return no("invalid");
    const link = this.#links.get(asks.code);
    if (link === undefined) return no(this.guessed ? "tooManyAttempts" : "linkUnknown");
    const again = link.used !== null && !link.over && link.used.key === asks.key && link.used.device.standing === "in";
    if (link.used !== null && !again) return no("linkUsed");
    if (link.over) return no("linkExpired");
    if (this.full && !again) return no("tooManyDevices");
    const known = [...this.#devices.values()].find((d) => d.key === asks.key && d.standing === "in");
    const device = link.used?.device ?? known ?? { key: asks.key, standing: "in" as const };
    // A new credential takes the place of the one before.
    for (const [token, whose] of this.#devices) if (whose === device) this.#devices.delete(token);
    link.used = { key: asks.key, device };
    return { answer: { status: 200, body: JSON.stringify(encodePairAnswer({ clientId: ClientId("client-this-browser") })) }, token: this.#credential(device) };
  }
}
