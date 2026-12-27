// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { KEY_WAIT_MS, browserKey, type KeyStore } from "./key.ts";

// What a browser keeps, as the contract of `KeyStore` says it. `scripts/central.mjs` holds the real one to it.
function keeps(): KeyStore {
  let kept: string | null = null;
  return { settle: (offered) => Promise.resolve((kept ??= offered)) };
}
const SHAPE = /^[A-Za-z0-9_-]{22,128}$/;

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("the client's key", () => {
  it("is the same each time this browser opens the app, and another in another browser", async () => {
    const browser = keeps();
    const first = await browserKey(browser);
    expect(first).toEqual({ key: expect.stringMatching(SHAPE) as string, kept: true });
    expect(await browserKey(browser)).toEqual(first);
    expect((await browserKey(keeps())).key).not.toBe(first.key);
  });

  it("is one for two tabs that load at once", async () => {
    const browser = keeps();
    const [one, two] = await Promise.all([browserKey(browser), browserKey(browser)]);
    expect(two).toEqual(one);
  });

  it("goes on from the one an older build kept, unless it has not the shape the service takes", async () => {
    const before = "b".repeat(64);
    const browser = keeps();
    expect(await browserKey(browser, () => before)).toEqual({ key: before, kept: true });
    expect((await browserKey(browser, () => "c".repeat(64))).key).toBe(before);
    expect((await browserKey(keeps(), () => "not a key")).key).toMatch(SHAPE);
  });

  it("serves the page when the browser keeps nothing, and says that it does not", async () => {
    const denied = () => {
      throw new DOMException("denied", "SecurityError");
    };
    for (const store of [{ settle: denied }, { settle: () => Promise.reject(new DOMException("full", "QuotaExceededError")) }]) {
      expect(await browserKey(store, denied)).toEqual({ key: expect.stringMatching(SHAPE) as string, kept: false });
    }
  });

  it("does not wait for ever for the browser", async () => {
    const key = browserKey({ settle: () => new Promise(() => {}) });
    await vi.advanceTimersByTimeAsync(KEY_WAIT_MS);
    expect((await key).kept).toBe(false);
  });

  it("does not count against the browser the time the page itself stood still", async () => {
    const answer = Promise.withResolvers<string>();
    const key = browserKey({ settle: () => answer.promise });
    // However long it stood, it finds its next timer due, and hears it before what the browser has to say.
    await vi.advanceTimersToNextTimerAsync();
    answer.resolve("b".repeat(64));
    expect(await key).toEqual({ key: "b".repeat(64), kept: true });
  });
});
