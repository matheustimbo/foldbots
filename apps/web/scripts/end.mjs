import assert from "node:assert/strict";
import { once } from "node:events";

/** Sends `signal` to `child`, a process this one started, and waits `limit` ms at most for its end. One that is still there is killed, and that is a failure. */
export async function end(child, signal, limit) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  const ended = once(child, "exit", { signal: AbortSignal.timeout(limit) });
  child.kill(signal);
  try {
    await ended;
  } catch {
    child.kill("SIGKILL");
    assert.fail(`the process did not end in ${limit / 1000} s of ${signal}`);
  }
}
