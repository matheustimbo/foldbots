// @vitest-environment node
// The owner's devices as the screens order them, and what the contract's cases say of them.
import { ClientId, DeviceLinkCode, Timestamp, decodeDevice, decodeReply, type Device } from "@foldbots/client-contract";
import { describe, expect, it } from "vitest";
import cases from "../../../../crates/client-contract/cases.json";
import { afterLinkAsked, aftermath, authorOf, byAuthor, byLastUse, deviceKind, keptNotes, letInBy, linkAt, readRemoved, type RemovedDevice } from "./devices.ts";

const id = (value: string) => ClientId(value);
const device = (clientId: string, { by, left, added = 1, seen = 1, name = clientId }: { by?: string; /** The service says whether its author left. */ left?: boolean; added?: number; seen?: number; name?: string } = {}): Device => ({
  clientId: id(clientId),
  name,
  addedAt: Timestamp(`2026-11-${String(added).padStart(2, "0")}T10:00:00Z`),
  lastSeenAt: Timestamp(`2026-12-${String(seen).padStart(2, "0")}T10:00:00Z`),
  way: "network",
  noticed: true,
  ...(by === undefined ? {} : { addedBy: id(by) }),
  ...(left === undefined ? {} : { authorRemoved: left }),
});
const read = (devices: readonly unknown[]) => devices.map((d) => decodeDevice(d));

describe("the kind of a device", () => {
  it.each([
    ["Celular antigo", "phone"],
    ["Safari no iPhone", "phone"],
    ["Chrome no Android", "phone"],
    ["Tablet da cozinha", "tablet"],
    ["Safari no iPad", "tablet"],
    ["Notebook do escritório", "notebook"],
    ["Chrome no Chromebook", "notebook"],
    ["Computador do escritório", "computer"],
    ["Monitor da recepção", "computer"],
    ["Firefox no Linux", "computer"],
    ["Edge no Windows", "computer"],
    ["TV da sala", "tv"],
    ["TELEVISÃO", "tv"],
    // The first word that says it wins.
    ["Celular da TV", "phone"],
    ["TV do tablet", "tv"],
    // Part of another word says nothing.
    ["Ativo", null],
    ["Aparelho da Ana", null],
    ["", null],
  ])("called %s is %s", (name, kind) => {
    expect(deviceKind(name)).toBe(kind);
  });
});

describe("the devices used lately", () => {
  it("come with this one first, and then the one seen last", () => {
    const devices = [device("a", { seen: 3 }), device("b", { seen: 9 }), device("me", { seen: 1 }), device("c", { seen: 5 })];
    expect(byLastUse(devices, id("me")).map((d) => d.clientId)).toEqual(["me", "b", "c", "a"]);
  });

  it("seen in the same hour keep the order of the list", () => {
    expect(byLastUse([device("a"), device("b"), device("c")], null).map((d) => d.clientId)).toEqual(["a", "b", "c"]);
  });
});

describe("the devices by who let them in", () => {
  const drawn = (devices: readonly Device[], removed: readonly RemovedDevice[] = [], all = devices) => byAuthor(devices, removed, all).map(({ device: d, depth, more }) => [d.clientId, depth, more.map(Number).join("")]);

  it("come under the one that let them in, the one added first first", () => {
    const devices = [device("c", { by: "a", added: 4 }), device("a", { added: 1 }), device("d", { by: "b", added: 5 }), device("b", { by: "a", added: 2 }), device("e", { added: 3 })];
    // `more`: at each level, whether another one comes below on the same line.
    expect(drawn(devices)).toEqual([
      ["a", 0, ""],
      ["b", 1, "1"],
      ["d", 2, "10"],
      ["c", 1, "0"],
      ["e", 0, ""],
    ]);
  });

  it("start a branch when their author is not in the list", () => {
    expect(drawn([device("b", { by: "gone" }), device("c", { by: "b" })])).toEqual([
      ["b", 0, ""],
      ["c", 1, "0"],
    ]);
  });

  it("start a branch when their author was removed, with those they let in", () => {
    const devices = [device("office"), device("phone", { by: "office", added: 2 }), device("tv", { by: "phone", added: 3 }), device("direct", { by: "office", added: 4 })];
    const notes = [{ clientId: id("laptop"), name: "Laptop", letIn: [id("phone")], looked: true }];
    const apart = [
      ["office", 0, ""],
      ["direct", 1, "0"],
      ["phone", 0, ""],
      ["tv", 1, "0"],
    ];
    expect(drawn(devices, notes)).toEqual(apart);
    // While the one that is noted is still in, nobody moved. It counts also when it is not among those that are drawn.
    const all = [...devices, device("laptop", { by: "office" })];
    expect(drawn(devices, notes, all).map(([name, depth]) => [name, depth])).toEqual([["office", 0], ["phone", 1], ["tv", 2], ["direct", 1]]);
  });

  it.each(cases.authors)("$about", ({ devices, unknownAuthor }) => {
    const list = read(devices);
    const rows = byAuthor(list, []);
    expect(rows.map((r) => r.device.clientId).sort()).toEqual(list.map((d) => d.clientId).sort());
    expect(list.filter((d) => d.addedBy !== undefined && !list.some((o) => o.clientId === d.addedBy)).map((d) => d.clientId)).toEqual(unknownAuthor);
    for (const { device: d, depth } of rows) if (unknownAuthor.includes(d.clientId)) expect(depth).toBe(0);
  });
});

describe("what a removal leaves behind", () => {
  const chain = [device("office", { name: "Office" }), device("laptop", { by: "office", name: "Laptop" }), device("phone", { by: "laptop" }), device("me", { by: "office" }), device("other", { by: "office" })];
  const removed = (name: string, ...letIn: string[]): RemovedDevice => ({ clientId: id(name.toLowerCase()), name, letIn: letIn.map(id), looked: false });

  it("is noted before the device leaves: who had come in by it, this one too", () => {
    expect(letInBy(chain, id("office"), []).map((d) => d.clientId)).toEqual(["laptop", "me", "other"]);
    expect(letInBy(chain, id("phone"), [])).toEqual([]);
  });

  it("has a device once, whatever the chain: who moved up was let in by the one that left first", () => {
    const [, , phone, me] = chain;
    const moved = [device("office", { name: "Office" }), device("phone", { by: "office" }), device("me", { by: "office" })];
    const first = [removed("Laptop", "phone")];
    expect(letInBy(moved, id("office"), first).map((d) => d.clientId)).toEqual(["me"]);
    const notes = [...first, removed("Office", ...letInBy(moved, id("office"), first).map((d) => d.clientId))];
    expect(aftermath([device("phone"), device("me")], notes, id("me"))).toEqual({ gone: ["Laptop", "Office"], left: [{ device: device("phone"), by: "Laptop" }] });
    expect([phone, me].map((d) => d && authorOf(d, chain, first))).toEqual([chain[1], chain[0]]); // while it is in, it is their author
  });

  it("says who let a device in only while that is true", () => {
    const list = [device("office"), device("phone", { by: "office" }), device("direct", { by: "office" }), device("alone"), device("lost", { by: "nobody" })];
    const authors = (notes: readonly RemovedDevice[]) => list.map((d) => authorOf(d, list, notes)).map((a) => (a === null || a === "removed" ? a : a.clientId));
    expect(authors([])).toEqual([null, "office", "office", null, null]);
    expect(authors([{ ...removed("Laptop", "phone", "alone"), looked: true }])).toEqual([null, "removed", "office", "removed", null]);
  });

  it("is told by the service when it says so, whatever this browser noted", () => {
    const list = [device("office", { left: false }), device("phone", { by: "office", left: true }), device("direct", { by: "office", left: false }), device("top", { left: true }), device("older", { by: "office" })];
    const authors = (notes: readonly RemovedDevice[]) => list.map((d) => authorOf(d, list, notes)).map((a) => (a === null || a === "removed" ? a : a.clientId));
    expect(authors([])).toEqual([null, "removed", "office", "removed", "office"]);
    // Let in again since by another, or never let in by that one: the note is of before. Of the last the service does not say.
    expect(authors([removed("Laptop", "office", "phone", "direct", "older")])).toEqual([null, "removed", "office", "removed", "removed"]);
    expect(letInBy(list, id("office"), []).map((d) => d.clientId)).toEqual(["direct", "older"]);
    expect(byAuthor(list, []).map(({ device: d, depth }) => [d.clientId, depth])).toEqual([["office", 0], ["direct", 1], ["older", 1], ["phone", 0], ["top", 0]]);
  });

  it("leaves no note once the owner looked, when the service says it of each", () => {
    const looked = { ...removed("Laptop", "phone", "tv"), looked: true };
    const [phone, tv] = [device("phone", { left: true }), device("tv", { left: true })];
    expect(keptNotes([phone, tv, device("me")], [looked], id("me"))).toEqual([]);
    expect(keptNotes([phone, tv, device("me")], [{ ...looked, looked: false }], id("me")), "they are still to look at").toHaveLength(1);
    expect(keptNotes([phone, device("tv"), device("me")], [looked], id("me")), "of one of them only the note tells").toEqual([looked]);
  });

  it("keeps its note while one of them is in, and shows it until the owner looked", () => {
    const list = [device("phone"), device("me")];
    const looked = { ...removed("Laptop", "phone", "tv"), looked: true };
    expect(keptNotes(list, [looked], id("me"))).toEqual([{ ...looked, letIn: ["phone"] }]);
    expect(aftermath(list, [looked], id("me"))).toBeNull();
    expect(keptNotes([device("me")], [looked], id("me"))).toEqual([]);
    // With this device alone left of it there is nothing to look at, and the note stays.
    expect(keptNotes([device("me")], [removed("Laptop", "me")], id("me"))).toEqual([{ ...removed("Laptop", "me"), looked: true }]);
  });

  it("is shown once it left, and not while it is still in", () => {
    const notes = [removed("Office", "laptop", "other")];
    expect(aftermath(chain, notes, null)).toBeNull();
    expect(aftermath(chain.slice(1), notes, null)).toMatchObject({ gone: ["Office"], left: [{ device: { clientId: "laptop" }, by: "Office" }, { device: { clientId: "other" }, by: "Office" }] });
  });

  it("goes on with those the next one had let in, and leaves out who left by any way", () => {
    const notes = [removed("Office", "laptop", "other"), removed("Laptop", "phone")];
    expect(aftermath([device("phone"), device("me")], notes, null)).toMatchObject({ gone: ["Office", "Laptop"], left: [{ device: { clientId: "phone" }, by: "Laptop" }] });
  });

  it("is nothing once nobody is left to look at", () => {
    expect(aftermath([device("me")], [removed("Office", "laptop")], null)).toBeNull();
  });
});

describe("the answer to a link that was asked for", () => {
  const does = { show: "show", endLink: "endLink", makeAnother: "makeAnother", sendAgain: "sendAgain", sayWhy: "sayWhy", nothing: "nothing" };
  it.each(cases.linkAnswers)("$about", ({ reply, waiting, then }) => {
    expect(does).toHaveProperty(then);
    expect(afterLinkAsked(decodeReply(reply), waiting)).toBe(then);
  });
});

describe("where a link is opened", () => {
  const CODE = DeviceLinkCode("L".repeat(22));
  it.each([
    ["at the address the service names", "https://casa.example", "http://localhost:4180", `https://casa.example/pair#${CODE}`, false],
    ["at the origin this client uses, when the service names none", null, "https://bots.example:8443", `https://bots.example:8443/pair#${CODE}`, false],
    ["nowhere else, by a name of the computer alone", null, "http://127.0.0.1:4180", `http://127.0.0.1:4180/pair#${CODE}`, true],
    ["nor by its other one", null, "http://localhost:4180", `http://localhost:4180/pair#${CODE}`, true],
    ["nor by its newer address", null, "http://[::1]:4180", `http://[::1]:4180/pair#${CODE}`, true],
  ])("is %s", (_, address, origin, url, hereOnly) => {
    expect(linkAt(address, origin, CODE)).toEqual({ url, hereOnly });
  });
});

describe("the notes of the removed devices, as this browser kept them", () => {
  const note = { clientId: "a", name: "Celular", letIn: ["b"], looked: true };
  it("are read back, and what is not one is left out", () => {
    expect(readRemoved(JSON.stringify([note, null, 3, { ...note, letIn: "b" }, { ...note, name: 1 }, { ...note, looked: undefined }]))).toEqual([note]);
  });
  it("are none when there is nothing, or something else", () => {
    expect([null, "{}", "3"].map(readRemoved)).toEqual([[], [], []]);
  });
});
