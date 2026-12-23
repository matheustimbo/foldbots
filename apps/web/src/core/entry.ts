// How this device gets in, before the socket: what the page asks the service over HTTP, and what each
// answer says of the device. The credential is a cookie no script reads, so nothing here ever holds one.
import { ClientKey, DeviceLinkCode, decodeEntryRefused, decodePairAnswer, decodePairRequest, encodePairRequest, encodeSessionRequest, type EntryRefusal } from "@foldbots/client-contract";

export interface DoorAnswer {
  readonly status: number;
  readonly body: string;
}

/** How the client asks the service about this device. Rejects when no answer came, or `signal` gave it up. */
export interface Door {
  post(path: "/session" | "/pair", body: string, signal: AbortSignal): Promise<DoorAnswer>;
}

/** What the page's address brought after its `#`: a code, or what is left of one. */
export interface Link {
  readonly code: string;
}

/**
 * What an answer says of this device. `older`: the service is older than the question. `unknown`: the
 * answer says nothing of the device, or none came.
 */
export type Verdict = { readonly is: "in" | "older" | "unknown" } | { readonly is: "refused"; readonly why: EntryRefusal };

/** Why this device gets no further. `notKept`: the browser does not keep its key, so no link would let it in for good. `linkCut`: the code has not the shape of one. */
export type Barred = EntryRefusal | "notKept" | "linkCut";

/**
 * Only a 401 with a reason says that the device is not authorised, a reason this build does not know too. Something
 * else on the way, or on the service's port, may answer 401 as well, and the space is not dropped for that.
 */
export function judgeSession(answer: DoorAnswer | null): Verdict {
  switch (answer?.status) {
    case 204:
      return { is: "in" };
    case 404:
      return { is: "older" };
    case 401: {
      const why = reasonIn(answer.body);
      return why === null ? { is: "unknown" } : { is: "refused", why };
    }
    default:
      return { is: "unknown" };
  }
}

/** The refusals the contract reads from the status alone. They say nothing of the link. */
const SAYS_NOTHING: ReadonlySet<number> = new Set([403, 413, 503]);

export function judgePair(answer: DoorAnswer | null): Verdict {
  if (answer === null || SAYS_NOTHING.has(answer.status)) return { is: "unknown" };
  if (answer.status === 200) return { is: isPairAnswer(answer.body) ? "in" : "unknown" };
  const why = reasonIn(answer.body);
  return why === null ? { is: "unknown" } : { is: "refused", why };
}

function reasonIn(body: string): EntryRefusal | null {
  try {
    return decodeEntryRefused(body).reason;
  } catch {
    return null;
  }
}

function isPairAnswer(body: string): boolean {
  try {
    decodePairAnswer(body);
    return true;
  } catch {
    return false;
  }
}

export const sessionBody = (key: string): string => JSON.stringify(encodeSessionRequest({ key: ClientKey(key) }));

/** Null when the link's code has not the shape of one: it was cut short, or is something else. */
export function pairBody({ code }: Link, key: string, name: string): string | null {
  const body = JSON.stringify(encodePairRequest({ code: DeviceLinkCode(code), key: ClientKey(key), name }));
  try {
    decodePairRequest(body);
    return body;
  } catch {
    return null;
  }
}

/**
 * Takes the link out of the page's address, and out of its history entry, as it is read. A code never
 * starts with a slash, and the address of a conversation always does.
 */
export function takeLink({ pathname, search, hash }: Pick<Location, "pathname" | "search" | "hash">, history: Pick<History, "replaceState">): Link | null {
  if (pathname !== "/pair") return null;
  // A conversation leaves the path too: a link pasted over it there would load no page to read it.
  const isLink = !hash.startsWith("#/");
  history.replaceState(null, "", `/${search}${isLink ? "" : hash}`);
  return isLink ? { code: hash.slice(1) } : null;
}

/** The door of the service whose socket is at `service`. */
export const httpDoor = (service: string): Door => ({
  post: async (path, body, signal) => {
    const response = await fetch(new URL(path, service.replace(/^ws/, "http")), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body,
      cache: "no-store",
      redirect: "error", // a redirect would take the code elsewhere
      signal,
    });
    return { status: response.status, body: await response.text() };
  },
});

/** How long a tab waits for its turn: longer than another takes to ask three times and hear nothing. */
const TURN_WAIT_MS = 60_000;

/**
 * Runs `run` in one tab of this browser at a time. The tabs share one cookie: of two that use a link at
 * once, the credential that is still good could reach the browser before the one it replaced.
 */
export async function oneTabAtATime<T>(run: () => Promise<T>): Promise<T> {
  // A browser has no locks in a page that did not come over HTTPS or from the computer itself.
  return "locks" in navigator ? navigator.locks.request("foldbots.entry", { signal: AbortSignal.timeout(TURN_WAIT_MS) }, run) : run();
}
