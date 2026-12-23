// The file of what the owner notices from one version to the next. Nothing in the app reads it: the updater does.
import { expect, it } from "vitest";
import changes from "../../changes.pt-BR.json" with { type: "json" };

it("each change has an id of its own, and one short sentence for the owner", () => {
  expect(new Set(changes.map(({ id }) => id)).size).toBe(changes.length);
  for (const change of changes) {
    expect(Object.keys(change)).toEqual(["id", "text"]);
    expect(change.id).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/);
    expect(change.text).toBe(change.text.trim());
    expect(change.text).toMatch(/\.$/);
    expect(Array.from(change.text).length).toBeLessThanOrEqual(200);
    expect(change.text).not.toMatch(/[\p{Cc}\p{Cf}<>]/u);
  }
});
