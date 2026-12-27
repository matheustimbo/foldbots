// @vitest-environment node
// The rules of the page that makes a bot, and of the folder it works in.
import { ClientId, FolderPath, SpaceId, type Bot, type FolderEntry } from "@foldbots/client-contract";
import { describe, expect, it } from "vitest";
import { FIRST_LOOK, canMakeBots, decodeKept, drawnLook, emptyFields, encodeKept, expectedFolderName, freshFolderName, fullOf, goOn, makeCommand, newDraft, pageFor, reopen, sameName, spokenInDraft, stepsLeft, takenBy, wrongWith, type BotDraft } from "./bots.ts";
import { nameFolder, placeOf, readWritten } from "./folders.ts";
import { initialState, type ClientState, type FolderKey, type FolderList, type KnownAbility } from "./model.ts";

const state = (over: Partial<ClientState> = {}, abilities: readonly KnownAbility[] = ["makeBots", "existingFolders"]): ClientState => ({
  ...initialState,
  serviceVersion: 5,
  spaces: [{ spaceId: SpaceId("sp"), name: "Lume" }],
  abilities: new Set(abilities),
  ...over,
});
const half = () => 0.5;
const guided = newDraft("guided", half);
const filled: BotDraft = { ...newDraft("quick", half), name: " Nuno ", job: "Textos" };
const named = (name: string) => ({ botId: name, name }) as unknown as Bot;

describe("which page opens", () => {
  it.each([
    [false, "guided"],
    [true, "quick"],
    [null, "quick"], // a service that does not tell is not one that says there never was a bot
  ] as const)("hadBots %s: %s", (hadBots, page) => expect(pageFor(state({ hadBots }))).toBe(page));

  it("none on a service of version 4, whatever it lists, nor on one that does not make bots", () => {
    expect(canMakeBots(state({ serviceVersion: 4 }))).toBe(false);
    expect(canMakeBots(state({}, []))).toBe(false);
    expect(canMakeBots(state())).toBe(true);
  });

  it("counts the bots before the conversations", () => {
    const bots = Array.from({ length: 50 }, (_, i) => named(`b${i}`));
    const channels = Array.from({ length: 100 }, () => ({}) as ClientState["channels"][number]);
    expect(fullOf(state({ bots, channels }))).toBe("bots");
    expect(fullOf(state({ bots: bots.slice(1), channels }))).toBe("conversations");
    expect(fullOf(state({ bots: bots.slice(1), channels: channels.slice(1) }))).toBeNull();
  });
});

describe("the guided page", () => {
  it("goes through the questions, and back to the first one that misses", () => {
    expect(guided.look).toEqual(FIRST_LOOK);
    expect(stepsLeft(guided)).toEqual(["name", "job", "folder"]);
    const third = goOn(goOn(guided));
    expect(third.at).toBe("job");
    const again = reopen(third, "look");
    expect(stepsLeft(again)).toEqual(["job", "folder"]);
    expect(goOn(again).at).toBe("job");
    expect(goOn(goOn(third)).at).toBe("rest");
  });

  it("calls a bot by its name only when that fits a sentence", () => {
    expect(spokenInDraft(filled)).toBe("Nuno");
    expect(spokenInDraft({ ...filled, name: "a".repeat(18) })).toBe("a".repeat(18));
    expect(spokenInDraft({ ...filled, name: "a".repeat(19) })).toBeNull();
    expect(spokenInDraft(guided)).toBeNull();
  });
});

describe("what misses", () => {
  it("names each empty field, and a name that is taken whatever its case, accents and spaces", () => {
    expect(emptyFields(guided)).toEqual(["name", "job"]);
    expect(wrongWith(state(), { ...guided, folder: null }).map((w) => `${w.field} ${w.why}`)).toEqual(["name missing", "job missing", "folder missing"]);
    expect(wrongWith(state({ bots: [named("Núno")] }), { ...filled, name: "nuno" })).toEqual([{ field: "name", why: "taken", by: "bot", name: "Núno" }]);
    expect(wrongWith(state(), { ...filled, name: "lume" })).toEqual([{ field: "name", why: "taken", by: "space", name: "Lume" }]);
  });
});

describe("the command", () => {
  it("has the draft as the contract takes it", () => {
    expect(makeCommand(state(), filled, "Escreve.")).toEqual({
      type: "makeBot",
      spaceId: "sp",
      name: "Nuno",
      job: "Textos",
      look: filled.look,
      folder: { kind: "fresh", name: "textos" },
      acts: "directly",
      publishes: "asksToSend",
      strength: "strongest",
      role: "Escreve.",
    });
    expect(makeCommand(state(), guided, null)).toBeNull();
    expect(makeCommand(state({}, []), filled, null)).toBeNull();
  });

  it("never carries what the service does not list", () => {
    const all: BotDraft = { ...filled, acts: "asksFirst", publishes: "onItsOwn", folder: { kind: "use", path: FolderPath("Projetos/cartazes"), git: true } };
    expect(makeCommand(state({}, ["makeBots"]), all, null)).toMatchObject({ acts: "directly", publishes: "asksToSend", folder: { kind: "fresh" } });
    const everything = state({}, ["makeBots", "existingFolders", "asksFirst", "publishOnItsOwn"]);
    expect(takenBy(everything, all)).toBe(all);
    expect(makeCommand(everything, all, null)?.folder).toEqual({ kind: "use", path: "Projetos/cartazes" });
  });

  it("draws another face for the same character", () => {
    const drawn = drawnLook({ ...FIRST_LOOK, temperament: "shy" }, () => 0.99);
    expect(drawn).toEqual({ shape: "loaf", color: "ice", eyes: "wide", mouth: "frown", cheek: "spot", temperament: "shy" });
    expect(drawnLook(FIRST_LOOK, () => 0.54).cheek).toBe("plain");
  });
});

// The same cases as the service's own, in `crates/central/src/names.rs`: a name that one takes, the other takes.
describe("two names", () => {
  it.each([
    ["Pipa", "PIPA"],
    ["José", "jose"],
    ["José", "Jose\u0301"],
    ["  Bia   Luz ", "bia luz"],
    ["Bia\u00a0Luz", "Bia Luz"],
    ["ÇÃO", "cao"],
    ["İnci", "inci"],
  ])("%j and %j are the same: capitals, accents and extra spaces make no other", (one, other) => expect(sameName(one, other)).toBe(true));

  it.each([
    ["Pipa", "Pipo"],
    ["Bia Luz", "BiaLuz"],
    ["कु", "कू"],
  ])("%j and %j are two: the marks of other scripts are vowels and tones", (one, other) => expect(sameName(one, other)).toBe(false));
});

describe("the folder made for a bot", () => {
  it.each([
    ["Textos", "textos"],
    ["  Edição de Vídeo ", "edicao-de-video"],
    ["C++ / café!", "c-cafe"],
    ["日本", "bot"],
  ])("%j: %s", (job, name) => expect(freshFolderName(job)).toBe(name));

  it("is expected to get a number beside one of its name", () => {
    expect(expectedFolderName("Textos", ["contas"])).toBe("textos");
    expect(expectedFolderName("Textos", ["Textos", "textos-2"])).toBe("textos-3");
  });
});

describe("what stays in the browser", () => {
  it("comes back as it was, with the text of a bot that was asked for", () => {
    const draft: BotDraft = { ...goOn(guided), name: "Nuno", folder: { kind: "use", path: FolderPath("Projetos/a"), git: true } };
    expect(decodeKept(encodeKept({ draft, asked: { text: "{}", clientId: ClientId("me") } }))).toEqual({ draft, asked: { text: "{}", clientId: "me" } });
    expect(decodeKept(JSON.stringify({ version: 1, draft, asked: { text: "{}" } })), "an older version did not say whom it asked").toEqual({ draft, asked: { text: "{}" } });
    expect(encodeKept({ draft: null, asked: null })).toBeNull();
  });
  it.each([null, "", "nope", "{}", '{"version":2,"draft":{}}', '{"version":1,"draft":{"name":3}}'])("reads nothing in %j", (text) => expect(decodeKept(text)).toEqual({ draft: null, asked: null }));
});

const entry = (name: string, over: Partial<FolderEntry> = {}): FolderEntry => ({ name: name as FolderEntry["name"], state: "free", git: false, ...over });
const list = (folders: readonly FolderEntry[], over: Partial<FolderList> = {}): FolderList => ({ folders, more: false, refused: null, ...over });
const read = (...lists: readonly (readonly [string, FolderList])[]) => ({ folders: new Map(lists.map(([path, l]) => [path as FolderKey, l])) });
const tree = read(
  ["", list([entry("FoldBots", { state: "openOnly" }), entry("Projetos", { state: "openOnly" })])],
  ["Projetos", list([entry("cartazes", { git: true }), entry("contas", { state: "takenByBot" }), entry("site", { state: "holdsBot" }), entry("later", { state: { raw: "x" } })])],
  ["Projetos/cartazes", list([])],
);
const at = (text: string, lists = tree, namedHere: readonly string[] = []) => placeOf(lists, readWritten(text), namedHere.map(FolderPath));

describe("a path the owner wrote", () => {
  it("takes ~/ and / at its ends, and shows no hidden folder", () => {
    expect(readWritten(" ~/Projetos/cartazes/ ")).toEqual({ is: "path", path: "Projetos/cartazes" });
    expect(readWritten("~")).toEqual({ is: "path", path: "" });
    expect(readWritten("Projetos/.git/x")).toEqual({ is: "hidden", upTo: "Projetos" });
    expect(readWritten(`a/${"b".repeat(1024)}`).is).toBe("impossible");
  });

  it("opens a folder whose state the one above it tells", () => {
    expect(at("Projetos/cartazes")).toMatchObject({ open: "Projetos/cartazes", state: "free", git: true, trouble: null, reads: ["Projetos", "Projetos/cartazes"] });
    expect(at("")).toMatchObject({ open: "", state: "home", reads: [""] });
  });

  it("says why it does not open, over the nearest one that does", () => {
    expect(at("Projetos/contas")).toMatchObject({ open: "Projetos", trouble: { why: "takenByBot" } });
    expect(at("Projetos/novo")).toMatchObject({ open: "Projetos", trouble: { why: "missing", name: "novo", make: "Projetos/novo" } });
    expect(at("Projetos/later")).toMatchObject({ open: "Projetos", trouble: { why: "unknown" } });
    expect(at(`Projetos/${"b".repeat(1024)}`)).toMatchObject({ trouble: { why: "notAllowed" } });
    expect(at("Projetos/.git")).toMatchObject({ open: "Projetos", trouble: { why: "notAllowed" } });
    // The home takes no new folder.
    expect(at("novo")).toMatchObject({ open: "", trouble: { why: "missing", make: null } });
    const deep = read(...tree.folders, ["Projetos/nada", list([], { refused: { refusal: "folderRefused", folderProblem: "missing" } })]);
    expect(at("Projetos/nada/fundo", deep)).toMatchObject({ open: "Projetos", trouble: { why: "missing", name: "fundo", make: null } });
  });

  it("keeps what the service said of one it does not open, also for a folder inside it", () => {
    const refused = (why: object) => read(...tree.folders, ["Projetos/cartazes", list([], { more: true, refused: { refusal: "folderRefused", ...why } })]);
    for (const path of ["Projetos/cartazes", "Projetos/cartazes/fundo"]) {
      expect(at(path, refused({ folderProblem: "cannotWork" }))).toMatchObject({ open: "Projetos", trouble: { why: "cannotWork" } });
      expect(at(path, refused({ folderProblem: { raw: "later" } }))).toMatchObject({ open: "Projetos", trouble: { why: "unknown", refusal: "folderRefused" } });
      expect(at(path, refused({ folderProblem: "notAllowed" }))).toMatchObject({ open: "Projetos", trouble: { why: "notAllowed" } });
    }
  });

  it("waits for a list, and for the rest of it before it says that a folder is not there", () => {
    expect(at("Outra/coisa")).toMatchObject({ state: null, list: null, trouble: null, reads: ["Outra"] });
    expect(at("Projetos/zz", read(["Projetos", list([entry("a")], { more: true })]))).toMatchObject({ state: null, trouble: null });
  });

  it("tells a computer that does not answer from a folder that is not there", () => {
    const away = list([], { more: true, refused: { refusal: "computerUnreachable" } });
    expect(at("Projetos/a", read(["Projetos", away])).noContact).toBe(true);
    expect(at("", read(["", away])).noContact).toBe(true);
  });

  it("shows one that the owner named here, and reads nothing for it", () => {
    expect(at("Projetos/novo", tree, ["Projetos/novo"])).toMatchObject({ open: "Projetos/novo", state: "new", trouble: null, reads: [] });
    expect(nameFolder("Projetos" as FolderKey, " novo ", ["cartazes"])).toEqual({ path: "Projetos/novo" });
    expect(nameFolder("Projetos" as FolderKey, "Cartazes", ["cartazes"])).toEqual({ wrong: "exists" });
    expect(nameFolder("Projetos" as FolderKey, ".x", [])).toEqual({ wrong: "hidden" });
    expect(nameFolder("Projetos" as FolderKey, "a/b", [])).toEqual({ wrong: "impossible" });
  });
});
