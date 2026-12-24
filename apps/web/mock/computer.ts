// The folders of the computer the bots run on, for the mock: the design's own example, and what the service says of
// each folder.
import { FolderName, FolderPath, type BotId, type CommandRejected, type FolderChoice, type FolderEntry, type FolderProblem } from "@foldbots/client-contract";

interface Folder {
  readonly folders: Map<string, Folder>;
  readonly git: boolean;
  /** The service never lets a bot work in it, and the owner may open it. */
  readonly openOnly: boolean;
}
interface Shape {
  readonly [name: string]: Shape | true;
}

/** `true` is `git` of the folder that has it, and `openOnly` the same. */
const example: Shape = {
  Documentos: { Contratos: {}, "Exposição de inverno": { "Áudios da visita": {} }, "Listas de convidados": {}, Recibos: {}, "Textos das salas": {} },
  Downloads: {},
  Imagens: { Jardim: {}, Portão: {} },
  Música: {},
  Projetos: {
    cartazes: {},
    catalogo: {},
    "contas-da-mostra": {},
    "convites-da-mostra": {},
    ferramentas: { openOnly: true, etiquetas: {}, inventario: {} },
    legendas: {},
    "loja-da-mostra": { git: true },
    "material-de-divulgacao-da-temporada-de-verao": {},
    "site-da-mostra": {},
  },
  Vídeos: {},
};

const folder = (shape: Shape): Folder => ({
  folders: new Map(Object.entries(shape).flatMap(([name, inside]) => (inside === true ? [] : [[name, folder(inside)] as const]))),
  git: shape.git === true,
  openOnly: shape.openOnly === true,
});

/** Where bots get their folders. The list of the home has it before it exists too. */
export const BOTS_FOLDER = "FoldBots";
/** The folders in a page: the contract's most. */
export const FOLDERS_PAGE = 96;

type Refusal = Pick<CommandRejected, "folderProblem" | "botId">;
const refusal = (folderProblem: FolderProblem, botId?: BotId): Refusal => ({ folderProblem, ...(botId === undefined ? {} : { botId }) });

export class MockComputer {
  readonly #home: Folder;
  /** Where each bot works. */
  readonly #bots = new Map<BotId, FolderPath>();

  constructor(places: Readonly<Record<string, string>> = {}, more: readonly string[] = []) {
    this.#home = folder(example);
    for (const path of more) this.#make(path);
    for (const [botId, path] of Object.entries(places)) {
      this.#make(path);
      this.#bots.set(botId as BotId, FolderPath(path));
    }
  }

  folderOf(botId: BotId): FolderPath | undefined {
    return this.#bots.get(botId);
  }

  leave(botId: BotId): void {
    this.#bots.delete(botId);
  }

  read(path: string | undefined, after: string | undefined): { readonly folders: readonly FolderEntry[]; readonly more: boolean } | Refusal {
    const names = path?.split("/") ?? [];
    if (names.some((name) => name.startsWith("."))) return refusal("notAllowed");
    const open = this.#at(names);
    if (open === undefined) return refusal("missing");
    const inside = [...open.folders.keys()].filter((name) => names.length > 0 || name !== BOTS_FOLDER).sort((a, b) => a.localeCompare(b, "pt-BR"));
    const all = names.length === 0 ? [BOTS_FOLDER, ...inside] : inside;
    const start = after === undefined ? 0 : all.indexOf(after) + 1;
    const page = all.slice(start, start + FOLDERS_PAGE);
    return { folders: page.map((name) => this.#entry([...names, name])), more: all.length > start + FOLDERS_PAGE };
  }

  /** The folder of a bot is gone from its place: moved, or deleted. */
  loseFolder(botId: BotId): void {
    const names = this.#bots.get(botId)?.split("/") ?? [];
    this.#at(names.slice(0, -1))?.folders.delete(names.at(-1) ?? "");
  }

  /** It is there again, at the same place. */
  returnFolder(botId: BotId): void {
    const path = this.#bots.get(botId);
    if (path !== undefined) this.#make(path);
  }

  /** Puts a bot where its owner chose, or says why not. */
  place(choice: FolderChoice): { readonly path: FolderPath; readonly settle: (botId: BotId) => void } | Refusal {
    switch (choice.kind) {
      case "fresh": {
        let name: string = choice.name;
        for (let n = 2; this.#at([BOTS_FOLDER, name]) !== undefined; n++) name = `${choice.name}-${n}`;
        return this.#settled(`${BOTS_FOLDER}/${name}`);
      }
      case "make": {
        const names = choice.path.split("/");
        if (names.some((name) => name.startsWith("."))) return refusal("notAllowed");
        if (names.length < 2) return refusal("topFolder");
        if (this.#at(names.slice(0, -1)) === undefined) return refusal("missing");
        return this.#at(names) === undefined ? this.#settled(choice.path) : refusal("exists");
      }
      case "use": {
        const names = choice.path.split("/");
        if (names.some((name) => name.startsWith("."))) return refusal("notAllowed");
        if (this.#at(names) === undefined) return refusal("missing");
        const { state, botId } = this.#entry(names);
        if (state === "takenByBot") return refusal("takenByBot", botId);
        if (names.length < 2) return refusal("topFolder");
        return state === "free" ? this.#settled(choice.path) : refusal("notAllowed");
      }
      case "$unknown":
        return refusal("cannotWork");
    }
  }

  #settled(path: string) {
    return {
      path: FolderPath(path),
      settle: (botId: BotId) => {
        this.#make(path);
        this.#bots.set(botId, FolderPath(path));
      },
    };
  }

  #entry(names: readonly string[]): FolderEntry {
    const path = names.join("/");
    const it = this.#at(names);
    const holder = [...this.#bots].find(([, at]) => at === path)?.[0];
    const base = { name: FolderName(names.at(-1) ?? ""), git: it?.git === true };
    if (holder !== undefined) return { ...base, state: "takenByBot", botId: holder };
    if (names.length > 1 && [...this.#bots.values()].some((at) => at.startsWith(`${path}/`))) return { ...base, state: "holdsBot" };
    return { ...base, state: names.length < 2 || it?.openOnly === true ? "openOnly" : "free" };
  }

  #at(names: readonly string[]): Folder | undefined {
    let at: Folder | undefined = this.#home;
    for (const name of names) at = at?.folders.get(name);
    return at;
  }

  #make(path: string): void {
    let at = this.#home;
    for (const name of path.split("/")) {
      const next = at.folders.get(name) ?? folder({});
      at.folders.set(name, next);
      at = next;
    }
  }
}
