// The updater that central.mjs plays to the real service, behind the two files where they meet: it reads the order in
// `asked`, answers it in `state`, and from there does what the flow says. It takes orders by the rules that the played
// updater of the service's own tests does (crates/central/tests/support/updater.rs).
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, renameSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** How often it reads the order that stands there. */
const READS_MS = 50;
/** The service takes one that touched nothing for a minute to be gone. */
const TOUCHES_MS = 10_000;
const LOOK_EVERY_MS = 60_000;
/** An order whose number is further ahead than this is ignored. */
const ORDERS_AHEAD = 1_000_000;
/** An offer that ended badly this often is brought at the computer. */
const TRIES = 3;

/** In whole seconds, as the file has every time. */
const time = (at = Date.now()) => new Date(at).toISOString().replace(/\.\d+Z$/, "Z");
/** The name of a version, as git would have it: no page may show it. */
export const commitOf = (day) => `${day}c0ffee`.repeat(5);
const madeOn = (day) => `2026-12-${day}T15:00:00Z`;

export class PlayedUpdater {
  /** Whether it takes the orders that come. If not, they stand there until it does. */
  reads = true;
  /** The words of the orders it took. */
  taken = [];
  #timers = [];

  /** It runs the version of day 23, and nobody looked yet. `folder` is made here, and is the flow's own. */
  constructor(folder) {
    this.folder = folder;
    mkdirSync(folder, { mode: 0o700 });
    this.state = { phase: "idle", since: time(), order: 0, running: 3, running_commit: commitOf(23), running_made: madeOn(23) };
    this.finds = { offer: commitOf(28), offer_made: madeOn(28), change1: "Os bots aceitam fotos grandes.", more_changes: 0 };
    this.comes();
  }

  /** It is there from now on. */
  comes() {
    this.#write();
    this.#timers = [setInterval(() => this.reads && this.#read(), READS_MS), setInterval(() => utimesSync(join(this.folder, "state"), new Date(), new Date()), TOUCHES_MS)];
  }

  /** It is gone, and what it said with it. */
  goes() {
    this.stop();
    rmSync(join(this.folder, "state"));
  }

  stop() {
    for (const timer of this.#timers) clearInterval(timer);
    this.#timers = [];
  }

  /** The state changes so. What is `undefined` is said no more. */
  says(change) {
    Object.assign(this.state, change);
    if (this.#timers.length > 0) this.#write();
  }

  enters(phase, change = {}) {
    this.says({ ...change, phase, since: time() });
  }

  /** The look ends, with what it finds. */
  found() {
    this.enters("idle", { looked: time(), ...this.finds });
  }

  fails(problem) {
    this.#ends("failed", { last_problem: problem });
  }

  wentBack() {
    this.#ends("wentBack");
  }

  updated() {
    const { offer, offer_made } = this.state;
    this.#ends("updated", { running: this.state.running + 1, running_commit: offer, running_made: offer_made, offer: undefined, offer_made: undefined, change1: undefined, more_changes: undefined, failures: undefined });
  }

  #ends(result, more = {}) {
    const { offer, run_at, run_order, failures = 0 } = this.state;
    const failed = result === "updated" ? {} : { failures: failures + 1, needs_computer: failures + 1 >= TRIES ? "failedThreeTimes" : undefined };
    const last = { last_offer: offer, last_result: result, last_problem: undefined, last_at: time(), last_run_at: run_at, last_run_order: run_order };
    this.enters("idle", { run_at: undefined, run_order: undefined, left_at: undefined, left_run_at: undefined, left_run_order: undefined, left_order: undefined, ...failed, ...last, ...more });
  }

  /** The order that stands in `asked`. */
  order() {
    let text;
    try {
      text = readFileSync(join(this.folder, "asked"), "utf8");
    } catch (error) {
      if (error.code === "ENOENT") return null;
      throw error;
    }
    const [, number, word, offer] = /^format=1\nnumber=([1-9]\d*)\nword=(look|start|leave)\n(?:offer=([0-9a-f]{40})\n)?$/.exec(text) ?? assert.fail(`an order of another shape: ${text}`);
    return { number: Number(number), word, offer };
  }

  #read() {
    const order = this.order();
    if (order === null || order.number <= this.state.order || order.number > this.state.order + ORDERS_AHEAD) return;
    const answer = this.#answer(order);
    this.taken.push(order.word);
    const said = { order: order.number, answer };
    const { run_at, run_order } = this.state;
    if (answer !== "taken" || (order.word === "leave" && run_at === undefined)) this.says(said);
    else if (order.word === "look") this.enters("looking", said);
    else if (order.word === "start") this.enters("fetching", { ...said, run_at: time(), run_order: order.number });
    else this.enters("idle", { ...said, run_at: undefined, run_order: undefined, left_at: time(), left_run_at: run_at, left_run_order: run_order, left_order: order.number });
  }

  #answer({ word, offer }) {
    const { phase, run_at, looked, needs_computer } = this.state;
    if (word === "leave" && run_at === undefined) return "taken";
    if (word !== "leave" && run_at !== undefined) return "updateOpen";
    if (word === "look") return looked !== undefined && Date.now() - Date.parse(looked) < LOOK_EVERY_MS ? "tooSoon" : "taken";
    if (offer !== this.state.offer) return "offerGone";
    if (word === "leave") return phase === "changing" ? "tooLate" : "taken";
    if (phase === "looking") return "busy";
    return needs_computer === undefined ? "taken" : "needsComputer";
  }

  #write() {
    const lines = Object.entries({ format: 1, ...this.state }).flatMap(([key, value]) => (value === undefined ? [] : [`${key}=${value}\n`]));
    const next = join(this.folder, "state.new");
    writeFileSync(next, lines.join(""), { mode: 0o600 });
    renameSync(next, join(this.folder, "state"));
  }
}
