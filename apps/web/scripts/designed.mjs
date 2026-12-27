// The states of the design of the owner's devices, by the design's own names: the address of each in the mock build, and
// what brings the page to it. They are seen on the day of the design's example (`onTheDay`).

/** A link of the right shape that is plainly nobody's (mock/door.ts). */
const LINK = "C".repeat(22);
/** The second press of a removal counts this long after the first (ui/removing.ts), in ms. */
const ARMED = 700;
/** An act that cannot be taken back counts this long after its button is still on screen (ui/still.ts), in ms. */
const SEEN = 1300;

const DEVICES = "#/ajustes/aparelhos";
const ADD = "Adicionar aparelho";

const card = (page, text) => page.getByRole("heading", { level: 2, name: text }).waitFor();
const row = (page, name) => page.locator(".device-row", { has: page.getByText(name, { exact: true }) });
const byAuthor = (page) => page.getByRole("button", { name: "Quem deixou entrar" }).click();
const devices = async (page) => page.locator(".devices").waitFor();
const press = (page, name, within = page) => within.getByRole("button", { name }).click();

const open = async (page, name) => {
  await row(page, name).click();
  await page.locator(".device-detail").waitFor();
};
export const arm = async (page, name) => {
  await open(page, name);
  await press(page, /^Remover/, page.locator(".device-detail"));
  await page.locator("[data-asks]").waitFor();
};
export const remove = async (page, name) => {
  await arm(page, name);
  await page.waitForTimeout(ARMED);
  await press(page, /^Confirmar/);
  await page.locator(".device-detail").waitFor({ state: "detached" });
};
/** An act that cannot be taken back, once the owner had the time to see its button. */
export const pressSeen = async (page, name) => {
  await page.waitForTimeout(SEEN);
  await press(page, name);
};
export const addDevice = async (page, shows = ".qr") => {
  await devices(page);
  await press(page, ADD);
  await page.locator(shows).waitFor();
};
const service = (page, does) => page.evaluate(does);

const door = (name, entry, says, more = {}) => ({ name, path: "pair", query: `entry=${entry}`, link: LINK, ready: (page) => card(page, says), ...more });
const list = (name, set, ready = devices, more = {}) => ({ name, query: `devices=${set}`, hash: DEVICES, ready, ...more });
const tree = (name, set, ready) =>
  list(name, set, async (page) => {
    await devices(page);
    await byAuthor(page);
    await ready?.(page);
  });

export const designed = [
  door("entrar", "link", "Que nome este aparelho vai ter?"),
  door("entrar-vazio", "link", "Que nome este aparelho vai ter?", {
    ready: async (page) => {
      await page.getByRole("textbox").fill("");
      await press(page, "Entrar");
      await page.getByText("Escreva um nome para continuar.").waitFor();
    },
  }),
  door("entrando", "linkPending", "Que nome este aparelho vai ter?", {
    ready: async (page) => {
      await press(page, "Entrar");
      await page.getByText("Entrando", { exact: true }).waitFor();
    },
  }),
  door("entrou", "link", "", {
    query: "entry=link&scenario=busy",
    ready: async (page) => {
      await press(page, "Entrar");
      await page.getByText(/^Pronto\. Este aparelho entrou como/).waitFor();
    },
  }),
  door("ja-dentro", "alreadyIn", "Este aparelho já estava dentro."),
  { name: "sem-link", query: "entry=notPaired", ready: (page) => card(page, "Este aparelho ainda não entrou.") },
  door("vencido", "linkExpired", "", { ready: enters("Este link não vale mais.") }),
  door("usado", "linkUsed", "", { ready: enters("Outro aparelho já entrou com este link.") }),
  door("nao-vale", "linkUnknown", "", { link: LINK.slice(1), ready: (page) => card(page, "Este link não está inteiro.") }),
  door("tentativas", "tooManyAttempts", "", { ready: enters("Foram muitas tentativas seguidas.") }),
  door("cheio", "tooManyDevices", "", { ready: enters("Já são 32 aparelhos, o máximo.") }),
  { name: "sem-contato", query: "entry=unreachable", ready: (page) => card(page, "O computador do FoldBots não respondeu.") },
  { name: "removido", query: "entry=removedLater", ready: (page) => card(page, "Este aparelho foi removido.") },
  {
    name: "removido-rascunho",
    query: "scenario=busy",
    hash: "#/c/channel-bot-musgo",
    ready: async (page) => {
      await page.locator(".composer textarea").fill("Um texto que não saiu");
      await service(page, () => window.mock.service.removeDevice(window.mock.service.devices.find((d) => d.clientId === "client-this-browser").clientId));
      await page.getByText("A mensagem que você ainda não tinha enviado se perdeu.").waitFor();
    },
  },
  { name: "esquecido", query: "entry=deviceExpired", ready: (page) => card(page, "Este aparelho ficou 90 dias parado.") },

  { name: "barra", query: "scenario=busy", beside: "empty-side" },
  { name: "ajustes", query: "scenario=busy", hash: "#/ajustes" },
  { name: "tema-auto", query: "scenario=busy", hash: "#/ajustes/aparencia" },
  { name: "tema", query: "scenario=busy", hash: "#/ajustes/aparencia", ready: (page) => page.evaluate(() => document.querySelector(`.theme-card [value="${document.documentElement.dataset.theme}"]`).click()) },

  list("quatro", "four"),
  list("um", "one", devices, { query: "devices=one&this=pc" }),
  list("doze", "twelve"),
  list("aberto", "twelve", (page) => open(page, "Celular do escritório")),
  list("remover", "twelve", (page) => arm(page, "Celular do escritório")),
  list("depois", "twelve", (page) => remove(page, "Celular do escritório")),
  list("depois-confirma", "twelve", async (page) => {
    await remove(page, "Celular do escritório");
    await press(page, "Remover Tablet da mostra");
  }),
  list("depois-segue", "twelve", async (page) => {
    await remove(page, "Notebook do escritório");
    await press(page, "Remover Celular do escritório");
    await page.waitForTimeout(ARMED);
    await press(page, "Confirmar Celular do escritório");
    await page.getByText("2 aparelhos saíram").waitFor();
  }),
  list("remover-quem", "four", (page) => open(page, page.viewportSize().width < 840 ? "Notebook" : "Computador")),
  list("remover-este", "four", (page) => open(page, page.viewportSize().width < 840 ? "Celular" : "Notebook")),
  list("falhou", "four", async (page) => {
    await arm(page, "Tablet da cozinha");
    await page.waitForTimeout(ARMED);
    await service(page, () => window.mock.service.goSilent(true));
    await press(page, /^Confirmar/);
    await service(page, () => {
      window.mock.service.goSilent(false);
      window.mock.service.dropConnections();
    });
    await page.getByText(/^Nada foi removido\./).waitFor();
    await page.locator(".connection-banner").waitFor({ state: "detached" });
  }),
  list("link-aberto", "four", async (page) => {
    await addDevice(page);
    await press(page, "Voltar aos aparelhos");
    await page.getByText(/^Ver o link aberto/).waitFor();
  }, { query: "devices=four&lasts=205" }),

  tree("quatro-quem", "four"),
  tree("doze-quem", "twelve"),
  tree("quem-aberto", "twelve", (page) => open(page, "Celular do escritório")),
  tree("quem-remover", "twelve", (page) => arm(page, "Celular do escritório")),
  tree("quem-depois", "twelve", (page) => remove(page, "Celular do escritório")),
  tree("quem-depois-meio", "twelve", (page) => remove(page, "Notebook do escritório")),
  tree("quem-ninguem", "twelve", async (page) => {
    await remove(page, "Computador");
    await pressSeen(page, /^Manter/);
    await page.locator(".after").waitFor({ state: "detached" });
  }),
  tree("quem-funda", "deep"),

  list("link", "four", addDevice, { query: "devices=four&lasts=293" }),
  list("link-usado", "four", async (page) => {
    await addDevice(page);
    await service(page, () => window.mock.service.letIn("Celular novo"));
    await card(page, /Celular novo.? entrou\.$/);
  }),
  list("link-vencido", "four", async (page) => {
    await addDevice(page);
    await page.getByText("Ninguém entrou com ele.", { exact: false }).waitFor();
  }, { query: "devices=four&lasts=1" }),
  list("link-trocado", "four", async (page) => {
    await addDevice(page);
    await service(page, () => window.mock.service.linkElsewhere(window.mock.service.devices[0].clientId));
    await card(page, "Este link não vale mais.");
  }),
  list("link-cheio", "four", async (page) => {
    await devices(page);
    await service(page, () => window.mock.service.refuseNext("tooManyDevices", "makeDeviceLink"));
    await press(page, ADD);
    await card(page, "Já são 32 aparelhos, o máximo.");
  }),
  list("link-falhou", "four", async (page) => {
    await devices(page);
    await service(page, () => window.mock.service.goSilent(true));
    await press(page, ADD);
    await service(page, () => {
      window.mock.service.goSilent(false);
      window.mock.service.dropConnections();
    });
    await card(page, "Não deu para fazer o link.");
    await page.locator(".connection-banner").waitFor({ state: "detached" });
  }),

  { name: "aviso", query: "scenario=busy&devices=new", ready: strip },
  { name: "aviso-conversa", query: "scenario=busy&devices=new", hash: "#/c/channel-bot-pipa", ready: strip },
  { name: "aviso-varios", query: "scenario=busy&devices=threeNew", ready: strip },
  {
    name: "aviso-nao",
    query: "scenario=busy&devices=new",
    ready: async (page) => {
      await strip(page);
      await pressSeen(page, "Não fui eu");
      await page.locator(".device-detail").waitFor();
    },
  },
];

function strip(page) {
  return page.locator(".strip").waitFor();
}

/** The owner keeps the suggested name, and the service answers. */
function enters(says) {
  return async (page) => {
    await press(page, "Entrar");
    await card(page, says);
  };
}

/** Moves the page's calendar to the Monday of the design's example, so that every date reads as there. Its clock runs on. */
export const onTheDay = (context, day = [2025, 11, 8, 11, 5]) =>
  context.addInitScript((day) => {
    const real = Date;
    const ahead = new real(...day).getTime() - real.now();
    globalThis.Date = class extends real {
      constructor(...given) {
        if (given.length === 0) super(real.now() + ahead);
        else super(...given);
      }
      static now() {
        return real.now() + ahead;
      }
    };
  }, day);
