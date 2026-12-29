// What a bot writes, as the owner sees it. The bot is a confined program: each rule here is tested as an attack.
import { BotId, ChannelId, MessageId, PersonId, Timestamp, type Message } from "@foldbots/client-contract";
import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import page from "../../index.html?raw";
import { EVERY_MARK } from "../../mock/scenario.ts";
import { MessageText } from "./BotText.tsx";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const message = (text: string, over: Partial<Message> = {}): Message => ({
  messageId: MessageId("m-1"),
  channelId: ChannelId("c-1"),
  author: { kind: "bot", botId: BotId("bot-1") },
  sentAt: Timestamp("2026-12-21T10:00:00Z"),
  text,
  attachments: [],
  state: "complete",
  ...over,
});
/** The balloon's content, with the app's own time after the text. */
const show = (text: string, over: Partial<Message> = {}) => render(<MessageText message={message(text, over)}>{<time>10:00</time>}</MessageText>).container;
const said = (root: Element) => root.querySelector(".message-text")?.textContent;

/** Everything a formatted message is made of. None of it loads, runs or paints from an address. */
const ELEMENTS = new Set(["DIV", "P", "SPAN", "STRONG", "EM", "DEL", "CODE", "PRE", "UL", "OL", "LI", "BLOCKQUOTE", "HR", "TABLE", "THEAD", "TBODY", "TR", "TH", "TD", "TIME"]);
const ATTRIBUTES = new Set(["class", "dir", "tabindex", "role", "aria-label", "value", "data-align"]);
const allowed = ({ name, value }: Attr) => (name === "style" ? /^--(?:digits|columns): \d+;$/.test(value) : ATTRIBUTES.has(name));
/** What of it could load or run something. */
const harmful = (root: Element) =>
  [...root.querySelectorAll("*")].flatMap((el) => [...(ELEMENTS.has(el.tagName) ? [] : [el.tagName]), ...[...el.attributes].filter((it) => !allowed(it)).map((it) => `${el.tagName} ${it.name}=${it.value}`)]);

const HOSTILE = [
  "![um gato](https://espia.example/gato.png?segredo=1) ![](http://espia.example/x)",
  "<img src=https://espia.example/x onerror=alert(1)><script>alert(1)</script><style>@import 'https://espia.example'</style>",
  "<link rel=preload href=https://espia.example/x> <iframe src=https://espia.example></iframe>",
  "[x](javascript:alert(1)) [y](data:text/html,<script>alert(1)</script>) <javascript:alert(1)>",
  "```html\n<img src=https://espia.example/x>\n```",
  "| <img src=x> | ![a](https://espia.example/a) |\n|---|---|\n| <b>b</b> | `<i>` |",
].join("\n\n");

describe("nothing is fetched because of a message", () => {
  it("shows a picture as its words and its address", () => {
    const root = show("Olhe: ![um gato](https://espia.example/gato.png)");
    expect(said(root)).toBe("Olhe: um gato (https://espia.example/gato.png)");
    expect(harmful(root)).toEqual([]);
  });
  it("says of a picture on the computer that it cannot be seen, and not where it is", () => {
    const root = show("Olhe:\n![um gato](/home/eu/gato.png)");
    expect(said(root)).toBe("Olhe:\num gato (imagem que não dá para mostrar)");
    expect(harmful(root)).toEqual([]);
  });
  it("draws nothing that loads, whatever is written", () => expect(harmful(show(HOSTILE))).toEqual([]));
  it("touches nothing of the page around it, and asks for nothing by script", () => {
    const asks = ["fetch", "Image", "XMLHttpRequest", "WebSocket", "EventSource", "Worker"].map((name) => {
      const ask = vi.fn();
      vi.stubGlobal(name, ask);
      return ask;
    });
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const around = () => [document.head.innerHTML, document.body.children.length];
    const before = around();
    const root = show(`${HOSTILE}\n\n${EVERY_MARK}`);
    for (const link of root.querySelectorAll("[role=link]")) for (const touch of [fireEvent.pointerOver, fireEvent.mouseOver, fireEvent.focus, fireEvent.pointerDown, fireEvent.mouseDown, fireEvent.touchStart]) touch(link);
    expect([around()[0], around()[1]]).toEqual([before[0], Number(before[1]) + 1]);
    for (const ask of [...asks, open]) expect(ask).not.toHaveBeenCalled();
  });
  it("asks the browser to look up no address of a link before it is followed", () => {
    expect(new DOMParser().parseFromString(page, "text/html").querySelector('meta[http-equiv="x-dns-prefetch-control"]')?.getAttribute("content")).toBe("off");
  });
});

describe("no HTML passes", () => {
  it("shows a tag as its characters, beside formatted text and inside it", () => {
    const root = show("**<b>Aprovado</b>** <button>Aprovar</button> &lt;i&gt;");
    expect(said(root)).toBe("<b>Aprovado</b> <button>Aprovar</button> &lt;i&gt;");
    expect(root.querySelector("b, button, i")).toBeNull();
  });
  it("is never given markup by the app", () => {
    const sources = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });
    expect(Object.keys(sources).length).toBeGreaterThan(50);
    expect(Object.entries(sources).filter(([, source]) => /dangerouslySetInnerHTML|innerHTML|insertAdjacentHTML|srcdoc/i.test(source)).map(([path]) => path)).toEqual([]);
  });
});

describe("a link", () => {
  const links = (text: string) => [...show(text).querySelectorAll("[role=link]")];
  const words = (text: string) => links(text).map((link) => link.textContent);
  const opened = () => vi.spyOn(window, "open").mockReturnValue(null);

  it("says where it goes", () => {
    expect(words("[meu banco](https://outro.example/entrar)")).toEqual(["meu banco (https://outro.example/entrar)"]);
    expect(words("[https://banco.example](https://outro.example/)")).toEqual(["https://outro.example/"]);
    expect(words("[Entre em www.banco.example](https://outro.example/)")).toEqual(["https://outro.example/"]);
    expect(words("Veja **https://a.example**.")).toEqual(["https://a.example"]);
    // A letter of another alphabet that looks the same.
    expect(words("https://b\u0430nco.example/")).toEqual(["https://xn--bnco-53d.example/"]);
  });
  it("is its address alone when its words are too long to be on screen with it", () => {
    const text = `[Entrar${"\u00A0".repeat(200)}.](https://outro.example/)`;
    expect(words(text)).toEqual(["(https://outro.example/)"]);
    expect(said(show(text))).toBe(`Entrar${"\u00A0".repeat(200)}. (https://outro.example/)`);
  });
  it("gives the browser no address to connect to before it is followed", () => {
    expect(show(`${HOSTILE}\n\n${EVERY_MARK}`).querySelector("a, area, [href], [src], [ping]")).toBeNull();
  });
  it("opens on a click and on Enter, in a tab that knows nothing of the app", () => {
    const open = opened();
    const [link] = links("[x](https://a.example/b)");
    if (link === undefined) throw new Error("no link");
    expect(link.getAttribute("tabindex")).toBe("0");
    fireEvent.click(link);
    fireEvent.keyDown(link, { key: "Enter" });
    expect(open.mock.calls).toEqual([1, 2].map(() => ["https://a.example/b", "_blank", "noopener,noreferrer"]));
  });
  it("opens on no other key, and once for an Enter that is held", () => {
    const open = opened();
    const [link] = links("[x](https://a.example/b)");
    if (link === undefined) throw new Error("no link");
    fireEvent.keyDown(link, { key: " " });
    fireEvent.keyUp(link, { key: " " });
    fireEvent.keyDown(link, { key: "Enter", repeat: true });
    fireEvent.keyDown(link, { key: "Enter", isComposing: true });
    expect(open).not.toHaveBeenCalled();
  });
  it("does not open when the owner has just selected some of it", () => {
    const open = opened();
    const [link] = links("[x](https://a.example/b)");
    if (link === undefined) throw new Error("no link");
    window.getSelection()?.selectAllChildren(link);
    fireEvent.click(link);
    expect(open).not.toHaveBeenCalled();
    window.getSelection()?.removeAllRanges();
  });
  it.each(["[x](javascript:alert(1))", "[x](data:text/html,x)", "[x](file:///etc/passwd)", "[x](#/c/channel-1)", "[x](/pair)", "[x](https://banco.example@outro.example/)", "[x](http://[::1]:4773/)", "[x](http://[::ffff:127.0.0.1]:4773/)"])(
    "is not made of any other address: %s",
    (text) => {
      const root = show(`**a** ${text}`);
      expect(root.querySelector("[role=link]")).toBeNull();
      expect(said(root)).toBe(`a ${text}`);
    },
  );
  it.each([
    `${window.location.origin}/pair#CCCC`,
    `https://${window.location.hostname}:8443/pair#CCCC`,
    "http://localhost:4773/pair#CCCC",
    "http://localhost./pair",
    "https://foldbots.localhost/",
    "https://127.0.0.1:4773/",
    "http://127.1.2.3/",
    "http://2130706433/",
    "http://0.0.0.0:4773/",
  ])("never leads into the app itself, by any of its names: %s", (own) => {
    const root = show(`[entrar](${own})`);
    expect(root.querySelector("[role=link]")).toBeNull();
    expect(said(root)).toBe(`entrar (${new URL(own).href})`);
  });
  it.each(["https://casa.example/pair", "http://casa.example:4773/pair", "https://CASA.example.:8443/", "http://127.0.0.1:4773/", "http://localhost/"])("nor when the page has a name on the network: %s", (own) => {
    const { jsdom } = globalThis as unknown as { jsdom: { reconfigure: (to: { url: string }) => void } };
    const here = window.location.href;
    jsdom.reconfigure({ url: "https://casa.example/" });
    try {
      expect(words(`[entrar](${own}) https://outra.example/ `)).toEqual(["https://outra.example/"]);
    } finally {
      jsdom.reconfigure({ url: here });
    }
  });
  it("leads to a host whose name only looks like one of the app's", () => {
    expect(words("https://localhost.example/ https://127.0.0.1.example/ https://10.0.0.1/ ")).toHaveLength(3);
  });
});

describe("characters a reader may not see", () => {
  it("stay as they were sent, in every kind of formatted text", () => {
    const root = show("**a\u202Eb** `c\u200Bd` *e\u2066f*\n\n- g\u202Eh");
    expect(said(root)).toBe("a\u202Eb c\u200Bd e\u2066fg\u202Eh");
  });
  it("cannot end the isolation of the text they are in", () => {
    // U+2069 ends an isolate that U+2066 to U+2068 opened. With none of its own open, it would end the app's.
    const root = show("**a\u2069\u202Eb** [c\u2069\u202Ed](https://a.example/) \u2067e\u2069\u2069");
    expect(said(root)).toBe("a\u202Eb c\u202Ed (https://a.example/) \u2067e\u2069");
  });
  it("are written out by the browser in an address", () => {
    expect(show("[x](https://a.example/\u202Egnp.exe)").querySelector("[role=link]")?.textContent).toBe("x (https://a.example/%E2%80%AEgnp.exe)");
  });
  it("find each piece of formatted text, and each address, with a direction of its own", () => {
    const root = show("**a** _b_ ~~c~~ `d` [e](https://a.example/)\n\n| f |\n|---|\n| g |");
    const pieces = [...root.querySelectorAll("strong, em, del, code, [role=link], [role=link] span, p, th, td")];
    expect(pieces.length).toBeGreaterThan(9);
    expect(pieces.filter((el) => !["auto", "ltr"].includes(el.getAttribute("dir") ?? "")).map((el) => el.outerHTML)).toEqual([]);
    expect([...root.querySelectorAll("[role=link] > span")].map((el) => [el.textContent, el.getAttribute("dir")])).toEqual([["e", "auto"], ["(https://a.example/)", "ltr"]]);
  });
});

describe("formatting ends with its message", () => {
  it.each(["**aberto", "`aberto", "```\naberto", "> aberto", "- aberto", "~~aberto", "[aberto", "| a |\n|---|\n| aberto", "# aberto", "<div>**aberto"])("%j holds nothing of the app's", (text) => {
    for (const state of ["complete", "failed", "writing"] as const) {
      const time = show(`**x**\n\n${text}`, { state }).querySelector("time");
      expect(time?.closest(".message-text, strong, em, del, code, pre, [role=link], li, blockquote, td")).toBeNull();
      cleanup();
    }
  });
});

describe("a message still being written", () => {
  it("draws every prefix of a message with every mark, and nothing that loads", () => {
    const at = (end: number) => <MessageText message={message(EVERY_MARK.slice(0, end), { state: "writing" })}>{null}</MessageText>;
    const { container, rerender } = render(at(0));
    const bad: [number, string[]][] = [];
    for (let end = 1; end <= EVERY_MARK.length; end++) {
      rerender(at(end));
      const found = harmful(container);
      if (found.length > 0) bad.push([end, found]);
    }
    expect(bad).toEqual([]);
    expect(container.querySelectorAll("strong, em, del, code, pre, [role=link], ul, ol, blockquote, hr, table").length).toBeGreaterThan(10);
  });
});

describe("a text with no mark", () => {
  it.each(["Os 212 testes passaram.", "Uma linha\noutra\n\n\n  fim  \n", "2 * 3 = 6, _x e <b>"])("shows as it always did: %j", (text) => {
    expect(show(text).innerHTML).toBe(`<p class="balloon-text"><span dir="auto" class="said fb-text-body message-text">${text.replace("<b>", "&lt;b&gt;")}</span>\u2002<time>10:00</time></p>`);
  });
  it("is what anyone but a bot writes, whatever is in it", () => {
    const root = show("**a** [x](https://a.example/)", { author: { kind: "person", personId: PersonId("person-2") } });
    expect(said(root)).toBe("**a** [x](https://a.example/)");
    expect(root.querySelector("strong, [role=link]")).toBeNull();
  });
});

describe("each kind of block", () => {
  it("is drawn as what it is", () => {
    const root = show("## Um\n\ntexto\n- a\n  1. b\n\n> c\n\n---\n```\nd\n```\n| e | f |\n|---|--:|\n| g | h |");
    const drawn = [...(root.querySelector(".message-text")?.children ?? [])].map((el) => el.tagName);
    expect(drawn).toEqual(["P", "P", "UL", "BLOCKQUOTE", "HR", "PRE", "DIV"]);
    expect(root.querySelector("ul > li > ol > li")?.textContent).toBe("b");
    expect([...root.querySelectorAll("td")].map((el) => el.dataset.align)).toEqual([undefined, "end"]);
  });
  it("adds no heading to the page, where the app's own are", () => {
    const root = show("# Pedido aprovado");
    expect(root.querySelector("h1, h2, h3, h4, h5, h6, [role=heading]")).toBeNull();
    expect(root.querySelector("p > strong")?.textContent).toBe("Pedido aprovado");
  });
  it("lets the keyboard scroll a code and a table, and names them", () => {
    const root = show("```\na\n```\n| b |\n|---|\n| c |");
    expect([...root.querySelectorAll("[tabindex='0']")].map((el) => el.getAttribute("aria-label"))).toEqual(["Código", "Tabela"]);
  });
  it("puts a table with a link where all of it is on screen, and still says it is a table", () => {
    const root = show("| a | b |\n|---|---|\n| [c](https://a.example/) | d |");
    const table = root.querySelector("[role=table]");
    expect(root.querySelector("[tabindex='0']:not([role=link])")).toBeNull();
    expect(table?.getAttribute("aria-label")).toBe("Tabela");
    expect(["row", "columnheader", "cell"].map((role) => table?.querySelectorAll(`[role=${role}]`).length)).toEqual([2, 2, 2]);
    expect(show("| a |\n|---|\n| c |").querySelector("[role=table]")).toBeNull();
  });
  it("counts as the bot counted", () => {
    expect([...show("3. a\n7. b").querySelectorAll("li")].map((li) => li.value)).toEqual([3, 7]);
  });
  it("renders a unified diff as a collapsible patch while preserving every line verbatim", () => {
    const root = show("```diff\n--- a/src/api.ts\n+++ b/src/api.ts\n@@ -1,2 +1,2 @@\n-const limit = 0;\n+const limit = 20;\n```");
    const patch = root.querySelector("details.patch");
    expect(patch?.hasAttribute("open")).toBe(true);
    expect(patch?.querySelector("summary")?.textContent).toContain("src/api.ts");
    expect(patch?.querySelector(".remove")?.textContent).toBe("-const limit = 0;");
    expect(patch?.querySelector(".add")?.textContent).toBe("+const limit = 20;");
    expect(patch?.textContent).toContain("--- a/src/api.ts");
  });
});
