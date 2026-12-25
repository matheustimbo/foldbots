// @vitest-environment node
import { describe, expect, it } from "vitest";
import { serviceAddress } from "./address.ts";

const PAGE = "https://bots.example/app/index.html?x=1#/c/1";

describe("the service's address", () => {
  it("is the first one that says something", () => {
    expect(serviceAddress(["wss://a.example/s", "wss://b.example/s"], PAGE)).toBe("wss://a.example/s");
    expect(serviceAddress([undefined, null, "", "  ", " wss://b.example/s "], PAGE)).toBe("wss://b.example/s");
  });

  it("is none when nothing says it: the app never guesses one", () => {
    expect(serviceAddress([], PAGE)).toBeNull();
    expect(serviceAddress([undefined, "  "], PAGE)).toBeNull();
  });

  it("takes a path on the page's own host, with the page's security", () => {
    expect(serviceAddress(["/service"], PAGE)).toBe("wss://bots.example/service");
    expect(serviceAddress(["/service"], "http://127.0.0.1:8080/")).toBe("ws://127.0.0.1:8080/service");
  });

  it("turns http into ws, and drops a fragment, which a socket refuses", () => {
    expect(serviceAddress(["https://a.example/s#part"], PAGE)).toBe("wss://a.example/s");
    expect(serviceAddress(["http://a.example/s"], PAGE)).toBe("ws://a.example/s");
  });

  it("is none for what no socket opens", () => {
    for (const bad of ["ftp://a.example/", "javascript:alert(1)", "wss://", "http://["]) expect(serviceAddress([bad], PAGE), bad).toBeNull();
  });
});
