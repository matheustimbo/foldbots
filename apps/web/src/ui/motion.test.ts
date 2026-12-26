import { expect, it, vi } from "vitest";
import { resetAllMotion } from "./motion.ts";

it("a change to reduced motion settles outstanding Lume effects and leaves other animations alone", () => {
  const root = document.createElement("div");
  const cancel = vi.fn();
  const other = vi.fn();
  Object.defineProperty(root, "getAnimations", {
    value: () => [{ id: "lume-motion", cancel }, { id: "unrelated", cancel: other }],
  });
  resetAllMotion(root);
  expect(cancel).toHaveBeenCalledOnce();
  expect(other).not.toHaveBeenCalled();
});
