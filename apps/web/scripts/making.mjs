// The states of the design of making a bot, by the design's own names: the address of each in the mock build, and what
// brings the page to it. After them, those that the contract brings and the design does not draw.
import { pressSeen } from "./designed.mjs";

const NEW_BOT = "#/novo-bot";
const press = (page, name, within = page) => within.getByRole("button", { name }).first().click();
const says = (page, text) => page.getByText(text).first().waitFor();
const asks = (page, text) => page.locator("#question", { hasText: text }).waitFor();
const service = (page, does, arg) => page.evaluate(does, arg);
/** Any name in the app's sentences stands between two marks that keep its direction to itself. */
const named = (before, name, after = "") => new RegExp(`${before}\u2068?${name}\u2069?${after}`);

// The first bot

const goOn = (page) => press(page, "Continuar");
const steps = ["look", "name", "job", "folder", "rest"];
/** Answers the questions before `step` as the design's example does. */
async function guidedTo(page, step, { name = "Nuno", job = "Textos" } = {}) {
  const at = steps.indexOf(step);
  await asks(page, "Que rosto o bot vai ter?");
  if (at > 0) {
    await goOn(page);
    await asks(page, "Que nome o bot vai ter?");
  }
  if (at > 1) {
    await page.getByRole("textbox").fill(name);
    await goOn(page);
    await asks(page, "vai fazer?");
  }
  if (at > 2) {
    await page.getByRole("textbox").fill(job);
    await goOn(page);
    await asks(page, "vai trabalhar?");
  }
  if (at > 3) {
    await goOn(page);
    await asks(page, "já pode começar.");
  }
}
const guided = (name, step, ready, more = {}) => ({
  name,
  query: "scenario=empty",
  hash: NEW_BOT,
  ready: async (page) => {
    await guidedTo(page, step, more.answers);
    await ready?.(page);
  },
});
const makesFirst = async (page) => {
  await press(page, named("^Criar ", "Nuno"));
  await says(page, named("^", "Nuno", " chegou\\.$"));
};
const FIRST = "Escreva um convite para um almoço";

// The next ones

const fill = async (page, name, job) => {
  await page.getByRole("textbox", { name: "Nome" }).fill(name);
  await page.getByRole("textbox", { name: /^Função/ }).fill(job);
};
const quick = (name, ready, query = "scenario=busy") => ({
  name,
  query,
  hash: NEW_BOT,
  ready: async (page) => {
    await page.getByRole("textbox", { name: "Nome" }).waitFor();
    await ready?.(page);
  },
});
const make = (page) => press(page, "Criar bot");

// The folder

async function toFolder(page, ...path) {
  await press(page, /^Pasta/);
  await page.getByRole("button", { name: /^Projetos/ }).waitFor();
  for (const name of path) {
    await page.locator(".rows .row", { has: page.getByText(name, { exact: true }) }).click();
    await page.locator(".folder-open .said", { hasText: name }).waitFor();
  }
}
const folder = (name, path, ready) =>
  quick(name, async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await toFolder(page, ...path);
    await ready?.(page);
  });
const writes = (text, answer) => async (page) => {
  await page.locator("#folder-path").fill(text);
  await says(page, answer);
};
const chosen = (job, last, ready) => async (page) => {
  await fill(page, "Nuno", job);
  await toFolder(page, "Projetos", last);
  await press(page, named("^Usar “", last));
  await says(page, "O bot vai mexer direto nos arquivos desta pasta.");
  await ready?.(page);
};
const refuse = (page, reason, why) => service(page, ([reason_, why_]) => globalThis.mock.service.refuseNext(reason_, "makeBot", why_), [reason, why ?? {}]);

const strip = (page) => page.locator(".strip").waitFor();
const notMine = async (page) => {
  await strip(page);
  await pressSeen(page, "Não fui eu");
  await says(page, "Não foi você");
};
const notice = (name, query, ready = strip, more = {}) => ({ name, query: `scenario=busy&${query}`, ready, ...more });

export const making = [
  { name: "b-inicio", query: "scenario=empty", ready: (page) => says(page, "Este vai ser o seu primeiro bot.") },
  guided("b-rosto", "look"),
  guided("b-nome", "name"),
  guided("b-faz", "job"),
  guided("b-pasta", "folder"),
  guided("b-resto", "rest"),
  guided("b-criando", "rest", async (page) => {
    await service(page, () => globalThis.mock.service.hold("makeBot"));
    await press(page, named("^Criar ", "Nuno"));
    await page.getByRole("button", { name: "Criando" }).waitFor();
  }),
  guided("b-chegou", "rest", makesFirst),
  guided("b-pedido", "rest", async (page) => {
    await makesFirst(page);
    await press(page, FIRST);
  }),
  guided("b-enviado", "rest", async (page) => {
    await makesFirst(page);
    await press(page, FIRST);
    await page.keyboard.press("Enter");
    await service(page, () => globalThis.mock.service.emit({ type: "botActivityChanged", botId: globalThis.mock.service.bots[0].botId, activity: "thinking" }));
    await says(page, /^Pode sair daqui\./);
  }),
  guided("g-escrito", "job", (page) => page.getByRole("textbox").fill("Convites")),
  guided("g-falta", "name", async (page) => {
    await goOn(page);
    await says(page, "Escolha uma ideia ou escreva um nome.");
  }),
  guided("g-existe", "folder", async (page) => {
    await page.getByRole("radio", { name: /^Em uma que já existe/ }).check({ force: true });
    await press(page, /^Pasta: Escolher/);
    for (const name of ["Documentos", "Textos das salas"]) {
      await page.locator(".rows .row", { has: page.getByText(name, { exact: true }) }).click();
      await page.locator(".folder-open .said", { hasText: name }).waitFor();
    }
    await press(page, /^Usar/);
    await says(page, "O bot vai mexer direto nos arquivos desta pasta.");
  }),
  guided("g-regra", "rest", (page) => press(page, /^Pergunta antes de enviar/)),
  guided("g-muda", "rest", async (page) => {
    await press(page, /^Nome/);
    await asks(page, "Que nome o bot vai ter?");
  }),
  guided("g-sem-contato", "rest", async (page) => {
    await service(page, () => globalThis.mock.service.loseComputer(true));
    await press(page, named("^Criar ", "Nuno"));
    await says(page, "O computador não respondeu.");
  }),
  guided("g-voltou", "job", async (page) => {
    await press(page, "Voltar");
    await says(page, named("^", "Nuno", " está esperando você\\.$"));
  }),
  guided("g-longo", "rest", undefined, { answers: { name: "Bartolomeu Montenegro Cavalcanti Pereira", job: "Acompanhamento de prazos" } }),

  quick("r-vazio"),
  quick("r-pronto", (page) => fill(page, "Nuno", "Cartazes")),
  quick("r-nome", async (page) => {
    await fill(page, "Pipa", "Cartazes");
    await make(page);
    await says(page, named("Já existe um bot chamado ", "Pipa", "\\. Escolha outro nome\\."));
  }),
  quick("r-abre", async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await press(page, /^Como trabalha/);
    await page.locator(".page-scroll").evaluate((el) => el.scrollTo(0, el.scrollHeight));
  }),
  quick("r-criado", async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await make(page);
    await says(page, named("", "Nuno", " trabalha em"));
  }),
  {
    name: "mais",
    query: "scenario=busy",
    ready: async (page) => {
      await press(page, "Novo pedido, bot ou canal");
      await page.getByRole("dialog").waitFor();
    },
  },
  { name: "nomes-longos", query: "scenario=busy&long" },
  quick("rosto", async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await press(page, "Mudar o rosto");
    await page.getByRole("heading", { level: 1, name: "Rosto" }).waitFor();
  }),

  folder("pasta", []),
  folder("pasta-dentro", ["Projetos"]),
  folder("pasta-usar", ["Projetos", "cartazes"]),
  folder("pasta-nao-existe", [], writes("Projetos/cartazes-2027", "Esta pasta não existe no computador.")),
  folder("pasta-de-outro", [], writes("Projetos/convites-da-mostra", named("^", "Pipa", " já trabalha nesta pasta\\. Escolha outra\\.$"))),
  folder("pasta-so-abre", ["Projetos", "ferramentas"]),
  folder("pasta-tem-bot", ["Documentos", "Exposição de inverno"]),
  folder("pasta-oculta", [], writes(".config", "Um bot não pode trabalhar nesta pasta. Escolha outra.")),
  folder("pasta-nova", ["Projetos"], (page) => press(page, "Criar uma pasta aqui")),
  folder("pasta-nova-nome", ["Projetos"], async (page) => {
    await press(page, "Criar uma pasta aqui");
    await page.getByRole("textbox", { name: "Nome da pasta nova" }).fill("cartazes-2027");
    await page.keyboard.press("Enter");
    await says(page, /^Esta pasta ainda não existe\./);
  }),
  quick("pasta-escolhida", chosen("Cartazes", "cartazes")),
  quick("pasta-git", chosen("Loja", "loja-da-mostra")),
  quick(
    "pasta-recusada",
    chosen("Cartazes", "cartazes", async (page) => {
      await refuse(page, "folderRefused", { folderProblem: "othersCanWrite" });
      await pressSeen(page, "Criar bot");
      await says(page, /^Outras pessoas deste computador/);
    }),
  ),
  quick("pasta-sem-contato", async (page) => {
    await service(page, () => globalThis.mock.service.loseComputer(true));
    await press(page, /^Pasta/);
    await says(page, "O computador não respondeu.");
  }),

  notice("av-bot", "devices=blue&placed=1"),
  notice("av-conversa", "devices=blue&placed=1", strip, { hash: "#/c/channel-bot-iris" }),
  notice("av-juntos", "devices=blueNew&placed=1"),
  notice("av-varios", "devices=blue&placed=3"),
  notice("av-nao", "devices=blue&placed=1", notMine),
  notice("av-nao-feito", "devices=four&placed=3", async (page) => {
    await notMine(page);
    await press(page, "Pausar os 3 bots");
    await says(page, "Os bots estão em pausa");
  }),
  notice("av-removido", "devices=blue&placed=1", async (page) => {
    await strip(page);
    await service(page, () => globalThis.mock.service.removeBot("bot-nuno"));
    await says(page, /Já foi removido\.$/);
  }),

  quick("lim-computador", async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await refuse(page, "computerFull");
    await make(page);
    await says(page, /Feche programas no computador/);
  }),
  guided("lim-computador-guia", "rest", async (page) => {
    await refuse(page, "computerFull");
    await press(page, named("^Criar ", "Nuno"));
    await says(page, /Feche programas no computador/);
  }),
  { name: "lim-bots", query: "scenario=busy&filled=bots", hash: NEW_BOT, ready: (page) => says(page, "Já são 50 bots, o máximo.") },
  { name: "lim-canais", query: "scenario=busy&filled=conversations", hash: NEW_BOT, ready: (page) => says(page, "Bots e canais já somam 100, o máximo.") },

  // Not drawn
  quick("x-reading", async (page) => {
    await service(page, () => globalThis.mock.service.hold("readFolders"));
    await press(page, /^Pasta/);
    await says(page, "As pastas ficam no computador do FoldBots.");
  }),
  quick("x-cannot-start", chosen("Cartazes", "cartazes", async (page) => {
    await refuse(page, "folderRefused", { folderProblem: "cannotWork" });
    await pressSeen(page, "Criar bot");
    await says(page, /^Um bot não pode começar nesta pasta agora/);
  })),
  quick("x-making", async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await service(page, () => globalThis.mock.service.hold("makeBot"));
    await make(page);
    await page.getByRole("button", { name: "Criando" }).waitFor();
  }),
  quick("x-new-folder-only", (page) => fill(page, "Nuno", "Cartazes"), "scenario=busy&abilities=makeBots"),
  quick("x-new-folder-refused", async (page) => {
    await fill(page, "Nuno", "Cartazes");
    await refuse(page, "folderRefused", { folderProblem: "cannotWork" });
    await make(page);
    await says(page, /^Um bot não pode começar nesta pasta agora/);
  }, "scenario=busy&abilities=makeBots"),
  guided("x-home-while-made", "rest", async (page) => {
    await service(page, () => globalThis.mock.service.hold("makeBot"));
    await press(page, named("^Criar ", "Nuno"));
    await page.getByRole("button", { name: "Criando" }).waitFor();
    await press(page, "Voltar");
    await page.getByRole("button", { name: "Acompanhar" }).waitFor();
  }),
  notice("x-not-dismissed", "devices=blue&placed=1", async (page) => {
    await notMine(page);
    await service(page, () => globalThis.mock.service.refuseNext("invalid", "noticeBots"));
    await pressSeen(page, "Já resolvi, tirar o aviso");
    await says(page, "O serviço não dispensou o aviso. Ele continua aqui.");
  }),
  notice("x-waiting", "devices=blue&placed=1&moved=2", async (page) => {
    await strip(page);
    await press(page, "Mais 2 pastas");
    await says(page, /na pasta \u2068?Jardim/);
  }),
  { name: "x-older-home", query: "scenario=empty&version=4", ready: (page) => says(page, "Ninguém precisa de você agora.") },
  { name: "x-older-address", query: "scenario=busy&version=4", hash: NEW_BOT },
];
