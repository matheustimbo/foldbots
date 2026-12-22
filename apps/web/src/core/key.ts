// Who this client is to the service. The service gives a key one `clientId`, on every connection.
// It is an identity, not a login.
import { CLIENT_KEY_MAX, CLIENT_KEY_MIN } from "@foldbots/client-contract";

const KEPT_AS = "foldbots.key";
/** What the contract takes: 128 random bits or more in base64url. */
const SHAPE = new RegExp(`^[A-Za-z0-9_-]{${CLIENT_KEY_MIN},${CLIENT_KEY_MAX}}$`);

/** The key this browser drew the first time, or one for this page alone when the browser keeps nothing. */
export function clientKey(storage: () => Storage): string {
  const drawn = Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) => byte.toString(16).padStart(2, "0")).join("");
  try {
    const kept = storage().getItem(KEPT_AS);
    if (kept !== null && SHAPE.test(kept)) return kept;
    storage().setItem(KEPT_AS, drawn);
  } catch {
    // A browser may refuse storage, or have none left.
  }
  return drawn;
}
