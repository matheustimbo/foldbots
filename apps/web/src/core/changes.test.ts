// @vitest-environment node
// The file of what the owner notices from one version to the next. Nothing in the app reads it: the updater does, by
// the rules of docs/update-files.md, and a file that breaks one of them offers a version with no sentence at all.
import { expect, it } from "vitest";
import changes from "../../changes.pt-BR.json" with { type: "json" };

it("each change is one short sentence for the owner, as the updater reads them", () => {
  expect(changes.length).toBeGreaterThan(0);
  expect(new Set(changes).size).toBe(changes.length);
  for (const change of changes) {
    expect(typeof change).toBe("string");
    expect(change).toBe(change.trim());
    expect(change).toMatch(/\.$/);
    expect(Array.from(change).length).toBeGreaterThanOrEqual(1);
    expect(Array.from(change).length).toBeLessThanOrEqual(200);
    expect(change).not.toMatch(/[\p{Cc}\p{Cf}<>]/u);
    // No path and no address, as far as a program can tell, and nothing that needs an escape the updater does not read.
    expect(change).not.toMatch(/:\/\/|www\.|@|\.\p{L}|\\/u);
  }
});
