import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { test } from "node:test";
import { end } from "./end.mjs";

/** A process that says it is up, after it did `first`, and then does nothing. */
async function up(first) {
  const child = spawn(process.execPath, ["-e", `${first}; setInterval(() => {}, 1000); console.log("up")`], { stdio: ["ignore", "pipe", "inherit"] });
  await once(child.stdout, "data");
  return child;
}

test("a process that ends on the signal is waited for, and ending it again is nothing", async () => {
  const child = await up("");
  await end(child, "SIGTERM", 60_000);
  assert.equal(child.signalCode, "SIGTERM");
  await end(child, "SIGKILL", 60_000);
});

test("a process that ignores the signal is killed at the limit, and that is a failure", { timeout: 20_000 }, async (t) => {
  const child = await up('process.on("SIGTERM", () => {})');
  t.after(() => child.kill("SIGKILL"));
  const ended = once(child, "exit");
  await assert.rejects(end(child, "SIGTERM", 200), /did not end in 0.2 s of SIGTERM/);
  assert.deepEqual(await ended, [null, "SIGKILL"]);
});
