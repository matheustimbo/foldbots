// @vitest-environment node
import { describe, expect, it } from "vitest";
import { TEXT_MAX } from "../core/model.ts";
import { linkShown, readMarks, settled, shortWords, spokenWords, type Block, type Piece } from "./marks.ts";

/** A short way to write what was read: `<b>`, `<i>`, `<s>`, `<c>` for code, and `<a address>`. */
function line(pieces: readonly Piece[]): string {
  return pieces
    .map((piece): string => {
      if ("to" in piece) return `<a ${piece.to}>${line(piece.words)}</a>`;
      if ("lost" in piece) return `<lost>${line(piece.lost)}</lost>`;
      const { text, code, struck, italic, bold } = piece;
      return [code && "c", struck && "s", italic && "i", bold && "b"].reduce<string>((inner, tag) => (tag ? `<${tag}>${inner}</${tag}>` : inner), text);
    })
    .join("");
}
function shape(block: Block): unknown {
  switch (block.kind) {
    case "paragraph":
      return line(block.pieces);
    case "heading":
      return { heading: line(block.pieces) };
    case "code":
      return { code: block.text };
    case "rule":
      return "----";
    case "quote":
      return { quote: block.blocks.map(shape) };
    case "list":
      return { list: block.items.map(({ number, blocks }) => [number ?? "-", ...blocks.map(shape)]) };
    case "table":
      return { head: block.head.map(line), rows: block.rows.map((row) => row.map(line)), align: block.align };
  }
}
const read = (text: string, writing = false) => readMarks(text, writing)?.map(shape) ?? null;
const one = (text: string, writing = false) => {
  const blocks = readMarks(text, writing);
  return blocks === null ? text : blocks.map((b) => (b.kind === "paragraph" ? line(b.pieces) : JSON.stringify(shape(b)))).join("|");
};

describe("a text with no mark", () => {
  it.each(["", "Os 212 testes passaram.", "Uma linha\noutra linha\n\n\n  um parágrafo  \n", "2 * 3 * 4 = 24", "snake_case_name e __dirname", "preço ~5 a ~7", "#rótulo e #2", "Nasci em\n1984. Foi bom.", "2026. Um bom ano", "a | b", "C:\\pasta\\nova", "-5 graus", "f(*args)", "5 > 3", "<b>Aprovado</b>", "&amp; &lt;"])(
    "is said to have none: %j",
    (text) => expect(readMarks(text, false)).toBeNull(),
  );
});

describe("marks inside a line", () => {
  it.each([
    ["**negrito** e *itálico* e _itálico_ e __negrito__", "<b>negrito</b> e <i>itálico</i> e <i>itálico</i> e <b>negrito</b>"],
    ["***os dois***", "<b><i>os dois</i></b>"],
    ["**fora *dentro* fora**", "<b>fora </b><b><i>dentro</i></b><b> fora</b>"],
    ["~~velho~~ novo", "<s>velho</s> novo"],
    ["**Nota:**texto colado", "<b>Nota:</b>texto colado"],
    ["pala**vra**", "pala<b>vra</b>"],
    ["um * dois ** três _ quatro **fim**", "um * dois ** três _ quatro <b>fim</b>"],
    ["2*3*4 e **sim**", "2*3*4 e <b>sim</b>"],
    ["um_nome_longo **sim**", "um_nome_longo <b>sim</b>"],
    ["**aberto sem fim e *certo*", "**aberto sem fim e <i>certo</i>"],
    ["**dois* **fim**", "**dois* <b>fim</b>"],
    ["***a** b*", "<b><i>a</i></b><i> b</i>"],
    ["****quatro**** **a**", "****quatro**** <b>a</b>"],
    ["\\*sem marca\\* **a**", "*sem marca* <b>a</b>"],
    ["`código` e ``um ` dentro``", "<c>código</c> e <c>um ` dentro</c>"],
    ["`**não** <b> [x](https://a.example)`", "<c>**não** <b> [x](https://a.example)</c>"],
    ["`sem fim **a**", "`sem fim <b>a</b>"],
    ["**`código`**", "<b><c>código</c></b>"],
    ["fim de linha  \nduro\\\ne **mole**\naqui", "fim de linha  \nduro\ne <b>mole</b>\naqui"],
  ])("%j", (text, expected) => expect(one(text)).toBe(expected));
});

describe("links", () => {
  it.each([
    ["[o PR](https://a.example/pull/1)", "<a https://a.example/pull/1>o PR</a>"],
    ["[**o** PR](http://a.example/x)", "<a http://a.example/x><b>o</b> PR</a>"],
    ["**[o PR](https://a.example/x)**", "<a https://a.example/x><b>o PR</b></a>"],
    ["[wiki](https://a.example/A_(b))!", "<a https://a.example/A_(b)>wiki</a>!"],
    ["Veja https://a.example/x, e (https://b.example/y).", "Veja <a https://a.example/x>https://a.example/x</a>, e (<a https://b.example/y>https://b.example/y</a>)."],
    ["<https://a.example/x>", "<a https://a.example/x>https://a.example/x</a>"],
    ["**https://a.example/x**", "<a https://a.example/x><b>https://a.example/x</b></a>"],
    ["![um gato](https://a.example/gato.png)", "<a https://a.example/gato.png>um gato</a>"],
    ["[a [b](https://b.example/) c](https://a.example/)", "[a <a https://b.example/>b</a> c](<a https://a.example/>https://a.example/</a>)"],
    ["[https://banco.example](https://outro.example/)", "<a https://outro.example/>https://banco.example</a>"],
  ])("%j", (text, expected) => expect(one(text)).toBe(expected));

  it("gives the address the browser would go to, and not the one that was written", () => {
    expect(one("[x](\u0001https://a.example)")).toBe("[x](\u0001<a https://a.example/>https://a.example</a>)");
    expect(one("[x](https://b\u0430nco.example/a\u202Eb)")).toBe("<a https://xn--bnco-53d.example/a%E2%80%AEb>x</a>");
    expect(one("[x](HTTPS:\\\\a.example)")).toBe("[x](HTTPS:\\\\a.example)");
  });

  it.each([
    "[x](javascript:alert(1))",
    "[x](JaVaScRiPt:alert(1))",
    "[x](data:text/html,oi)",
    "[x](file:///etc/passwd)",
    "[x](#/c/channel-1)",
    "[x](/pair)",
    "[x](//a.example)",
    "[x](https://banco.example@outro.example/)",
    "[x](https://)",
    "<javascript:alert(1)>",
    "https://banco.example@outro.example/",
  ])("leaves every other address as its characters: %j", (text) => expect(readMarks(text, false)).toBeNull());

  it.each([
    ["![x](data:image/png;base64,AAAA)", "<lost>x</lost>"],
    ["Veja: ![um **gato**](/home/eu/gato.png)!", "Veja: <lost>um <b>gato</b></lost>!"],
    ["**![um gato](gato.png)**", "<lost><b>um gato</b></lost>"],
    ["![](/home/eu/gato.png) ![ ](data:image/png;base64,AA/AA)", "<lost>gato.png</lost> <lost>image</lost>"],
    ["![x](javascript:alert(1))", "<lost>x</lost>"],
    ["`![x](a.png)` \\![x](a.png)", "<c>![x](a.png)</c> ![x](a.png)"],
  ])("gives the words of a picture that is not of the web, and never where it is: %j", (text, expected) => {
    expect(one(text)).toBe(expected);
    if (!text.includes("`")) for (const said of [spokenWords(text), shortWords(text, false)]) expect(said).not.toMatch(/!\[|\(|\/home/);
  });
});

describe("lines", () => {
  it.each(["\r", "\r\n", "\u001C", "\u001D", "\u001E", "\u0085", "\u2029"])("end at every character that ends a paragraph for the order of text: %j", (end) => {
    for (const text of [`**a${end}b**`, `- **a${end}  b**`, `> *a*${end}> b`, `| **a** |${end}|---|${end}| b |`, `\`a${end}b\``, `\`\`\`${end}a${end}b`, `[a${end}b](https://a.example/)`])
      expect(read(text), JSON.stringify(text)).toEqual(read(text.replaceAll(end, "\n")));
  });
  it("are blank when they hold nothing a reader sees", () => {
    expect(read(`um${"\n\u200B".repeat(60)}\n \u2800\u3164\n**dois**`)).toEqual(["um", "<b>dois</b>"]);
  });
  it("are one in the words of a link", () => {
    expect(one("[a\nb\nc](https://a.example/)")).toBe("<a https://a.example/>a b c</a>");
    expect(one("[a\n\u200B\nb](https://a.example/)")).not.toContain(">a");
  });
});

describe("blocks", () => {
  it("reads a list right after a paragraph, as models write", () => {
    expect(read("Mudei:\n- um\n- **dois**\n\nPronto.")).toEqual(["Mudei:", { list: [["-", "um"], ["-", "<b>dois</b>"]] }, "Pronto."]);
    expect(read("-   um\n\n    mais")).toEqual([{ list: [["-", "um", "mais"]] }]);
    expect(read("Passos:\n1. um\n2. dois")).toEqual(["Passos:", { list: [[1, "um"], [2, "dois"]] }]);
  });
  it("nests a list by two, three or four spaces, and by a tab", () => {
    const nested = { list: [["-", "a", { list: [["-", "b"], ["-", "c"]] }], ["-", "d"]] };
    for (const by of ["  ", "   ", "    ", "\t"]) expect(read(`- a\n${by}- b\n${by}- c\n- d`)).toEqual([nested]);
    expect(read("1. a\n  - b\n    - c\n2. d")).toEqual([{ list: [[1, "a", { list: [["-", "b", { list: [["-", "c"]] }]] }], [2, "d"]] }]);
  });
  it("keeps the numbers the bot wrote, also after code between two items", () => {
    expect(read("1. a\n```\nls\n```\n2. b\n5. c")).toEqual([{ list: [[1, "a"]] }, { code: "ls" }, { list: [[2, "b"], [5, "c"]] }]);
  });
  it("keeps code and a second paragraph inside their item", () => {
    expect(read("- a\n\n  mais\n\n  ```sh\n  - x\n\n  ls\n  ```\n- b")).toEqual([{ list: [["-", "a", "mais", { code: "- x\n\nls" }], ["-", "b"]] }]);
  });
  it("ends a list at a line that is not in it", () => {
    expect(read("- a\nfora")).toEqual([{ list: [["-", "a"]] }, "fora"]);
    expect(read("- a\n1. b")).toEqual([{ list: [["-", "a"]] }, { list: [[1, "b"]] }]);
  });
  it("shows the mark of a task as text", () => {
    expect(read("- [ ] fazer\n- [x] feito")).toEqual([{ list: [["-", "[ ] fazer"], ["-", "[x] feito"]] }]);
  });
  it("reads code with a fence, with four spaces, and with a fence that never closes", () => {
    expect(read("```ts\nconst a = **1**;\n\n  b\n```\nfim")).toEqual([{ code: "const a = **1**;\n\n  b" }, "fim"]);
    expect(read("~~~\n```\n~~~")).toEqual([{ code: "```" }]);
    expect(read("Rode:\n\n    ls\n\n    pwd\n\nfim")).toEqual(["Rode:", { code: "ls\n\npwd" }, "fim"]);
    expect(read("```\na\n- b")).toEqual([{ code: "a\n- b" }]);
    expect(read("```isto era texto\na")).toEqual([{ code: "isto era texto\na" }]);
    expect(read("```<b>oi</b>\na")).toEqual([{ code: "<b>oi</b>\na" }]);
  });
  it("reads headings, quotes and rules", () => {
    expect(read("# Um\n### Dois ##\ntexto\n---\n> a\n> - b\nfora")).toEqual([{ heading: "Um" }, { heading: "Dois" }, "texto", "----", { quote: ["a", { list: [["-", "b"]] }] }, "fora"]);
    expect(read("***\n* * *\n___")).toEqual(["----", "----", "----"]);
  });
  it("reads a table, and loses no cell of a row longer or shorter than its head", () => {
    expect(read("Veja:\n| a | b |\n|:--|--:|\n| **1** | 2 | 3 |\n| x \\| y |\nfim")).toEqual([
      "Veja:",
      { head: ["a", "b"], rows: [["<b>1</b>", "2", "3"], ["x | y"]], align: ["start", "end"] },
      "fim",
    ]);
    expect(read("a | b\n--- | :-:\n1 | 2")).toEqual([{ head: ["a", "b"], rows: [["1", "2"]], align: [null, "center"] }]);
    expect(read("| a | b |\n|---|\n**x**")).toEqual(["| a | b |\n|---|\n<b>x</b>"]);
  });
});

/** Every kind of formatting, as a model writes it. */
const SAMPLE = [
  "# Resumo",
  "Troquei a **recursão** por uma *fila* em `resize.rs` e ~~apaguei~~ movi o teste.",
  "- um item com [o PR](https://a.example/pull/1)",
  "  - outro, **dentro**",
  "1. primeiro",
  "2. segundo",
  "",
  "> uma citação",
  "",
  "| Caso | Tempo |",
  "|---|--:|",
  "| HEIC | 48 ms |",
  "",
  "```sh",
  "cargo test -- --nocapture",
  "```",
  "---",
  "Mais em https://a.example/docs.",
].join("\n");

describe("a message still being written", () => {
  /** The kinds of its blocks, one letter for each. */
  const kinds = (text: string) => (settled(text) === "" ? [] : (readMarks(settled(text), true)?.map((b) => b.kind) ?? ["paragraph"]));

  it("takes an open mark as one that will close, so its shape is there from the start", () => {
    expect(one("Uma **nota impor", true)).toBe("Uma <b>nota impor</b>");
    expect(one("Uma `cargo te", true)).toBe("Uma <c>cargo te</c>");
    expect(one("Uma **nota impor")).toBe("Uma **nota impor");
  });
  it("shows no mark that is about to close, in any kind of block", () => {
    for (const text of ["# Um **tít", "- um **it", "> uma **cit", "| a | **b", "| a |\n|---|\n| **b", "- a\n  - `b"]) expect(JSON.stringify(read(text, true)), text).not.toMatch(/\*\*|`/);
  });
  it("waits for the next piece before it shows a mark at the very end", () => {
    expect(["**", "Uma **", "Uma **nota*", "Uma\n-", "Uma\n- ", "Uma\n##", "```", "Uma\n--", "Uma\n1", "Uma\n1984", "|a|b|\n|--"].map(settled)).toEqual(["", "Uma ", "Uma **nota", "Uma\n", "Uma\n", "Uma\n", "", "Uma\n", "Uma\n", "Uma\n1984", "|a|b|\n"]);
  });
  it("draws a table from its first line, and an open fence as code", () => {
    expect(read("| a | b", true)).toEqual([{ head: ["a", "b"], rows: [], align: [] }]);
    expect(read("| a | b |\n", true)).toEqual([{ head: ["a", "b"], rows: [], align: [] }]);
    expect(read("| a | b |")).toBeNull();
    expect(read("```sh\nls", true)).toEqual([{ code: "ls" }]);
  });
  it("makes no link of an address whose end is still to come", () => {
    expect(one("**a** https://a.exam", true)).toBe("<b>a</b> https://a.exam");
    expect(one("**a** [x](https://a.exam", true)).toBe("<b>a</b> [x](https://a.exam");
    expect(one("**a** https://a.example e", true)).toBe("<b>a</b> <a https://a.example/>https://a.example</a> e");
  });
  it("never takes back the kind of a block once shown, at any prefix of a long sample", () => {
    let before: string[] = [];
    for (let end = 1; end <= SAMPLE.length; end++) {
      const now = kinds(SAMPLE.slice(0, end));
      expect(now.slice(0, before.length), JSON.stringify(SAMPLE.slice(0, end))).toEqual(before);
      before = now;
    }
    expect(before).toEqual(["heading", "paragraph", "list", "list", "quote", "table", "code", "rule", "paragraph"]);
  });
});

it("says a message aloud without its marks, with the address of a link", () => {
  expect(spokenWords("**Pronto**, veja [o PR](https://a.example/1):\n- `um`\n- dois")).toBe("Pronto, veja o PR (https://a.example/1):\num\ndois");
  expect(spokenWords("Veja https://a.example/1 **já**")).toBe("Veja https://a.example/1 já");
  expect(spokenWords("sem marca\n\n")).toBe("sem marca\n\n");
});

describe("the short words of a message", () => {
  it.each([
    ["**Pronto**, veja [o PR](https://a.example/1):\n- `um`\n- dois", "Pronto, veja o PR: um dois"],
    ["# Resumo\n\n> citação\n\n1. um\n2. dois\n\n---\n```sh\nls -la\n```", "Resumo citação 1. um 2. dois ls -la"],
    ["| a | b |\n|---|---|\n| c | d |", "a, b c, d"],
    ["[https://banco.example](https://outro.example/)", "https://outro.example/"],
    ["Veja https://a.example/1 **já**", "Veja https://a.example/1 já"],
    ["sem marca\n\n  e duas linhas\n", "sem marca e duas linhas"],
    ["2 * 3 * 4", "2 * 3 * 4"],
    ["a\u2029**b\u2069\u202Ec**", "a b\u202Ec"],
    ["a\u2069\u202Eb", "a\u202Eb"],
    ["---", "---"],
    ["", ""],
  ])("are on one line and without its marks: %j", (text, words) => expect(shortWords(text, false)).toBe(words));

  it.each([
    ["Uma **nota impor", "Uma nota impor"],
    ["Uma nota *", "Uma nota"],
    ["Veja [o PR](https://a.exam", "Veja o PR"],
    ["Veja [o PR]", "Veja o PR"],
    ["Veja [o P", "Veja o P"],
    ["Rode `cargo te", "Rode cargo te"],
  ])("show no mark that the end of the preview cut: %j", (text, words) => expect(shortWords(text, true)).toBe(words));
});

describe("the words of a link", () => {
  const shown = (words: string, to = "https://outro.example/") => {
    const link = linkShown({ to, words: [{ text: words }] });
    return [link.words?.map(({ text }) => text).join("") ?? null, link.address];
  };
  it.each([
    "https:\u200B//banco.example",
    "h\u2060ttps://banco.example",
    "https: //banco.example",
    "https:\u2044\u2044banco.example",
    "https\uFF1A\uFF0F\uFF0Fbanco.example",
    "Entre em www.banco.example",
    "w\u200Bww.banco.example",
    "www\u3002banco.example",
    "Entre em banco.example/entrar",
    "banco\u200B.example\u2215entrar",
  ])("are left out when a reader could take them for another address: %j", (words) => expect(shown(words)).toEqual([null, "https://outro.example/"]));
  it.each(["meu banco", "install.sh", "marks.ts:12", "src/ui/marks.ts", "HTTP/2 em detalhe", "Sobre http e https", "PR #12: corrige a fila", "v1.2/v1.3"])("stay beside the address when they are not one: %j", (words) =>
    expect(shown(words)).toEqual([words, "https://outro.example/"]),
  );
  it("are no part of the link when they are too long to be on screen with the address", () => {
    const beside = (words: string) => linkShown({ to: "https://a.example/", words: [{ text: words }] }).far;
    expect(["Relatório de vendas de dezembro", "a".repeat(60), "\u6F22".repeat(30)].map(beside)).toEqual([false, false, false]);
    expect(["a".repeat(61), "\u6F22".repeat(31), `Entrar${"\u00A0".repeat(4000)}.`, `Entrar${"\u00A0".repeat(120)}`, "Entrar \uFDFD", "\u{1242B}"].map(beside)).toEqual([true, true, true, true, true, true]);
  });
});

it("shows the words of a link beside its address, or the address alone when they could pass for one", () => {
  const shown = (words: string, to = "https://outro.example/") => {
    const link = linkShown({ to, words: [{ text: words }] });
    return [link.words?.map(({ text }) => text).join("") ?? null, link.address];
  };
  expect(shown("meu banco")).toEqual(["meu banco", "https://outro.example/"]);
  expect(shown("banco.example")).toEqual(["banco.example", "https://outro.example/"]);
  for (const words of ["https://banco.example", "vá a HTTPS://banco.example/x", "www.banco.example", "", " "]) expect(shown(words)).toEqual([null, "https://outro.example/"]);
  expect(shown("https://outro.example")).toEqual([null, "https://outro.example"]);
});

/** Texts of the largest size there is, each made to cost the most. */
const heaviest = (): [string, string][] => {
  const fill = (piece: string) => piece.repeat(Math.ceil(TEXT_MAX / piece.length)).slice(0, TEXT_MAX);
  return [
    ...["*", "**", "*a ", "**a ", "*a **b _c __d ~~e ", "*_", "_*~~", "***a", "a**", "[", "![", "[]", "[a](", "[](https://a", "[a](https://a.b/(", "[a](https://a.b/) ", "https://a.b/ ", "https://a", "<https://a", "`", "`a", "` `` ``` ", "\\", "> ", ">", "- ", "- a\n", "1. ", "# ", "#", "|", "a|", "|\n", "a|\n", " ", "\t", "\n", "~~~\n", "```\n", " -", "\u2069", ")", "](https://a.b)", "a b "].map((piece): [string, string] => [JSON.stringify(piece), fill(piece)]),
    ["a table of many cells", `${"|a".repeat(2000)}\n${"|-".repeat(2000)}\n${fill("|\n").slice(0, 8000)}`],
    ["ticks of every length", Array.from({ length: 178 }, (_, i) => "`".repeat(i + 1)).join(" ")],
    ["a list in a list", Array.from({ length: 180 }, (_, i) => `${" ".repeat(i)}- a`).join("\n").slice(0, TEXT_MAX)],
    ["a list in a list on one line", `${"- ".repeat(TEXT_MAX / 2 - 1)}a`],
    ["blanks and then a word", `# a${" ".repeat(TEXT_MAX - 4)}b`],
    ["blanks in a cell", `|a|\n|${" ".repeat(TEXT_MAX - 7)}x|`],
  ];
};

it("reads the heaviest text of the largest size in a time that follows its length", () => {
  readMarks(SAMPLE, false);
  const took = heaviest().map(([name, text]) => {
    const runs = [0, 1, 2].map((n) => {
      const from = performance.now();
      readMarks(settled(text), n === 1);
      return performance.now() - from;
    });
    return { name, ms: Math.min(...runs) };
  });
  // Each takes a few ms. A reading that follows the square of the length takes seconds.
  expect(took.filter(({ ms }) => ms > 150)).toEqual([]);
});

it("nests no deeper than a page can hold", () => {
  const depth = (blocks: readonly Block[]): number => Math.max(0, ...blocks.map((b) => (b.kind === "quote" ? 1 + depth(b.blocks) : b.kind === "list" ? 1 + Math.max(...b.items.map((i) => depth(i.blocks))) : 0)));
  expect(depth(readMarks(">".repeat(TEXT_MAX), false) ?? [])).toBe(4);
  expect(depth(readMarks(`${"- ".repeat(TEXT_MAX / 2 - 1)}a`, false) ?? [])).toBe(4);
});

it("loses no letter of a text, whatever its marks", () => {
  const pieces = ["a", "b", "9", " ", "\n", "\n\n", "**", "*", "_", "`", "```", "~~", "- ", "1. ", "> ", "# ", "|", "|-|\n", "[", "](", ")", "https://a.example/", "    ", "\\", "<b>", "!"];
  let seed = 7;
  const next = () => (seed = (seed * 48271) % 2147483647);
  const letters = (text: string) => text.replace(/[^\p{L}\p{N}]/gu, "");
  const said = (block: Block): string => {
    switch (block.kind) {
      case "paragraph":
      case "heading":
        return words(block.pieces);
      case "code":
        return block.text;
      case "rule":
        return "";
      case "quote":
        return block.blocks.map(said).join("");
      case "list":
        return block.items.map(({ number, blocks }) => `${number ?? ""}${blocks.map(said).join("")}`).join("");
      case "table":
        return [block.head, ...block.rows].flat().map(words).join("");
    }
  };
  const words = (of: readonly Piece[]): string => of.map((p) => ("to" in p ? words(p.words) + (words(p.words) === p.to ? "" : p.to) : "lost" in p ? words(p.lost) : p.text)).join("");
  for (let n = 0; n < 3000; n++) {
    const text = Array.from({ length: 24 }, () => pieces[next() % pieces.length]).join("").replace(/(`{3,}|~{3,})(?: *[\w+#.-]+)+/g, "$1"); // the name of a language is not shown
    const blocks = readMarks(text, n % 2 === 0);
    if (blocks !== null) expect(letters(blocks.map(said).join("")), JSON.stringify(text)).toBe(letters(text));
  }
});
