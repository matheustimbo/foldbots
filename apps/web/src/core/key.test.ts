import { beforeEach, describe, expect, it } from "vitest";
import { clientKey } from "./key.ts";

const browser = () => window.localStorage;
beforeEach(() => window.localStorage.clear());

describe("the client's key", () => {
  it("is the same each time this browser opens the app, and another in another browser", () => {
    const key = clientKey(browser);
    expect(clientKey(browser)).toBe(key);
    window.localStorage.clear();
    expect(clientKey(browser)).not.toBe(key);
  });

  it("has the shape the service takes, whatever was kept", () => {
    expect(clientKey(browser)).toMatch(/^[A-Za-z0-9_-]{22,128}$/);
    for (const name of Object.keys(window.localStorage)) window.localStorage.setItem(name, "not a key");
    const key = clientKey(browser);
    expect(key).toMatch(/^[A-Za-z0-9_-]{22,128}$/);
    expect(clientKey(browser)).toBe(key);
  });

  it("serves the page when the browser keeps nothing", () => {
    const refuses = () => {
      throw new DOMException("denied", "SecurityError");
    };
    expect(clientKey(refuses)).toMatch(/^[A-Za-z0-9_-]{22,128}$/);
  });
});
