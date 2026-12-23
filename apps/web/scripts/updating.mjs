// The states of the design of updates, by the design's own names: the address of each in the mock build, and what brings
// the page to it. Those with `x-` have no drawing. They are seen on the day of the design's example (`UPDATE_DAY`).
// Then whole updates, in which the page does load itself again: what a test without a browser cannot show.

/** The version in use is of the 23rd, and the one offered of the 28th. */
export const UPDATE_DAY = [2026, 11, 28, 14, 21];
/** The second press counts this long after the first (ui/removing.ts), and an early press after a button came does nothing, in ms. */
const ARMED = 700;
/** The strip's buttons count this long after they are still on screen (ui/still.ts), in ms. */
const SEEN = 1300;

const PAGE = "#/ajustes/atualizacao";
const SETTINGS = "#/ajustes";
const CORAL = "#/c/channel-bot-coral";
const BENTO = "#/c/channel-bot-bento";
const TEXT = "Pode fechar as três issues repetidas de ontem?";

const card = (page, title) => page.getByRole("heading", { level: 2, name: title }).waitFor();
const press = (page, name) => page.getByRole("button", { name, exact: typeof name === "string" }).click();
/** Presses until it counts: on a busy machine the button is on screen later than its time says, and a press too soon does nothing. */
const pressUntilDone = async (page, name, wait) => {
  const button = page.getByRole("button", { name, exact: true });
  for (let tries = 0; tries < 6 && (await button.count()) > 0; tries++) {
    await page.waitForTimeout(wait);
    await button.click({ timeout: 2000 }).catch(() => {}); // it went meanwhile
    await page.waitForTimeout(150);
  }
};
const updater = (page, does) => page.evaluate((what) => void window.mock.service.updater[what](), does);
const toast = (page, text) => page.locator(".toast", { hasText: text }).waitFor();
const field = (page) => page.locator(".composer input");
/** So many bots work, and so many wait for an answer. */
const bots = async (page, working, waiting = 0) => {
  await page.evaluate(
    ([working, waiting]) => {
      const { service } = window.mock;
      service.bots.forEach((bot, i) => service.emit({ type: "botChanged", bot: { ...bot, activity: i < working ? "working" : i < working + waiting ? "asking" : "idle" } }));
    },
    [working, waiting],
  );
  // The count moves the button, and a button that moves takes its question back.
  await page.locator(".at-work", { hasText: working === 0 ? "Nenhum bot" : `${working} bot` }).waitFor();
  await page.waitForTimeout(250);
};
const arm = async (page) => {
  await press(page, "Atualizar");
  await page.locator("[data-asks]").waitFor();
};
const confirm = async (page) => {
  await arm(page);
  await pressUntilDone(page, "Confirmar: atualizar", ARMED);
};
const leave = (page) => pressUntilDone(page, "Cancelar a atualização", ARMED);
const newer = (page) =>
  page.evaluate(() => {
    const { updater } = window.mock.service;
    updater.offer({ ...updater.update.offer, offerId: "offer_29", madeAt: new Date(Date.now() - 60_000).toISOString(), changes: ["Um bot em pausa volta mais rápido.", "A lista de aparelhos mostra quem deixou entrar cada um."] });
  });
/** The new version runs, and the page loads itself again when nothing holds it. */
const change = async (page) => {
  await updater(page, "change");
  await page.waitForTimeout(100);
  await page.evaluate(() => window.mock.service.updater.comeBack("updated"));
};
const writes = async (page) => {
  await field(page).waitFor();
  await field(page).fill(TEXT);
};
const banded = (page) => page.locator(".band").waitFor();
/** This browser began the update that ended so. */
const began = async (page) => {
  await page.evaluate(() => localStorage.setItem("foldbots.startedUpdate", "offer_28"));
  await page.reload();
};
const goesTo = (page, hash) => page.evaluate((to) => void (window.location.hash = to), hash);

const state = (name, update, title, ready, more = {}) => ({
  name,
  query: `scenario=busy&update=${update}`,
  hash: PAGE,
  ready: async (page) => {
    if (title !== null) await card(page, title);
    await ready?.(page);
  },
  ...more,
});
const ended = (name, update, title, more = {}) => state(name, update, null, async (page) => {
  await began(page);
  await card(page, title);
}, more);
const row = (name, query) => ({ name, query: `scenario=busy&${query}`, hash: SETTINGS, ready: (page) => page.locator(".setting").first().waitFor() });
const over = (name, update, hash, ready) => ({ name, query: `scenario=busy&update=${update}`, hash, ready });

const OFFERED = /^Há uma versão nova/;
const FAILED = "A atualização não deu certo, e nada mudou.";

export const updating = [
  row("linha", "update=current"),
  row("linha-nova", "update=offer"),
  row("linha-preparando", "update=building"),
  row("linha-nenhuma", "update=current&abilities=makeBots,existingFolders"),
  state("procurando", "looking", "Procurando uma versão nova…"),
  state("igual", "current", "Você já tem a versão mais nova."),
  state("semresposta", "noAnswer", "Não deu para procurar."),
  state("oferta", "offer", OFFERED, (page) => bots(page, 2)),
  state("oferta-cinco", "offerThree", OFFERED, (page) => bots(page, 2)),
  state("oferta-mais", "offerMore", OFFERED, (page) => bots(page, 2)),
  state("oferta-internas", "offerInternal", OFFERED, (page) => bots(page, 2)),
  state("oferta-nenhum", "offer", OFFERED, (page) => bots(page, 0)),
  state("oferta-um", "offer", OFFERED, (page) => bots(page, 1)),
  state("oferta-varios", "offer", OFFERED, (page) => bots(page, 5)),
  state("oferta-espera", "offer", OFFERED, (page) => bots(page, 2, 1)),
  state("oferta-confirma", "offer", OFFERED, async (page) => { await bots(page, 2); await arm(page); }),
  state("oferta-dia", "offerSameDay", OFFERED, (page) => bots(page, 2)),
  state("oferta-trocou", "offer", OFFERED, async (page) => {
    await bots(page, 2);
    await arm(page);
    await newer(page);
    await toast(page, "Chegou uma versão ainda mais nova.");
  }),
  state("oferta-falhou", "offer", OFFERED, async (page) => {
    await bots(page, 2);
    await page.evaluate(() => window.mock.service.loseComputer(true));
    await confirm(page);
    await page.getByText("A atualização não começou.").waitFor();
  }),
  state("baixando", "fetching", "Baixando a versão nova."),
  state("montando", "building", "Montando a versão nova."),
  state("cancelando", "building", "Montando a versão nova.", async (page) => {
    await page.evaluate(() => window.mock.service.hold("leaveUpdate"));
    await leave(page);
    await card(page, "Cancelando a atualização…");
  }),
  state("cancelada", "building", "Montando a versão nova.", async (page) => {
    await leave(page);
    await card(page, "A atualização foi cancelada.");
  }),
  state("cancelar-tarde", "building", "Montando a versão nova.", async (page) => {
    await page.evaluate(() => window.mock.service.refuseNext("updateChanging", "leaveUpdate"));
    // The button stays after the refusal: one press that counts, and no other.
    for (let tries = 0; tries < 6 && (await page.evaluate(() => window.mock.service.received("leaveUpdate").length)) === 0; tries++) {
      await page.waitForTimeout(ARMED);
      await press(page, "Cancelar a atualização");
    }
    await toast(page, "Não deu tempo de cancelar.");
    await updater(page, "change");
    await card(page, "Trocando de versão.");
  }),
  over("troca-inicio", "changingAway", "", banded),
  over("troca-conversa", "changingAway", CORAL, async (page) => {
    await writes(page);
    await banded(page);
    await page.waitForTimeout(500); // the connection goes a moment after the page has the space
    await field(page).press("Enter");
    await toast(page, "Ainda não dá para enviar.");
  }),
  state("trocando", "changingAway", "Trocando de versão."),
  over("demora-conversa", "lateAway", CORAL, async (page) => { await writes(page); await banded(page); }),
  state("demorando", "lateAway", "Está demorando mais que o normal."),
  state("pronto", "building", "Montando a versão nova.", async (page) => {
    await change(page);
    await card(page, "O FoldBots está na versão de 28 de dezembro.");
  }),
  over("pronto-inicio", "building", "", async (page) => {
    await change(page);
    await toast(page, "Pronto. O FoldBots está na versão de 28 de dezembro.");
  }),
  over("pronto-texto", "building", CORAL, async (page) => {
    await writes(page);
    await change(page);
    await page.getByText("O FoldBots foi atualizado").last().waitFor();
  }),
  over("pronto-texto-confirma", "building", CORAL, async (page) => {
    await writes(page);
    await change(page);
    await press(page, "Recarregar");
    await page.getByText("O texto que você escreveu vai se perder.").waitFor();
  }),
  ended("falhou-espaco", "failedNoRoom", FAILED),
  ended("falhou-internet", "failedNetworkLost", FAILED),
  ended("falhou-montar", "failedCannotBuild", FAILED),
  ended("falhou-desligou", "failedInterrupted", FAILED),
  ended("falhou-historico", "historyChanged", "O histórico das versões mudou."),
  ended("falhou-outro", "failedUnknown", FAILED),
  ended("falhou-tres", "failedThreeTimes", "Esta versão já falhou 3 vezes."),
  over("falhou-inicio", "failedNoRoom", "", async (page) => { await began(page); await page.getByRole("button", { name: "Ver o motivo" }).waitFor(); }),
  ended("voltou", "wentBack", /^A versão nova não ligou/),
  over("voltou-inicio", "wentBack", "", async (page) => { await began(page); await page.getByRole("button", { name: "Ver o motivo" }).waitFor(); }),
  state("computador", "computer", "Esta atualização precisa ser feita no computador."),
  over("aviso", "notice", "", (page) => page.locator(".strip").waitFor()),
  over("aviso-conversa", "notice", CORAL, (page) => page.locator(".strip").waitFor()),
  // On a short list: with 200% zoom the names at the end of a group of the busy one are cut, notice or not.
  { ...over("aviso-longo", "noticeLong", "", (page) => page.locator(".strip").waitFor()), query: "scenario=ordinary&update=noticeLong" },
  over("aviso-nao", "notice", "", async (page) => {
    await page.locator(".strip").waitFor();
    await pressUntilDone(page, "Não fui eu", SEEN);
    await page.locator(".devices").waitFor();
  }),
  state("outro-montando", "otherBuilding", "Montando a versão nova."),
  state("outro-longo", "otherLong", "Montando a versão nova."),
  state("outro-trocando", "otherChanging", "Trocando de versão."),

  // No drawing
  over("x-nunca-procurou", "neverLooked", "", async (page) => {
    await page.evaluate(() => { window.mock.service.refuseConnections(true); window.mock.service.dropConnections(); });
    await page.locator(".connection-banner").waitFor();
    await goesTo(page, PAGE);
    await card(page, "Falta procurar uma versão nova.");
  }),
  over("x-computador-mudo", "lookSilent", "", async (page) => {
    await page.evaluate(() => window.mock.service.loseComputer(true));
    await goesTo(page, PAGE);
    await card(page, "Não deu para procurar.");
  }),
  state("x-oferta-antiga", "offerOld", OFFERED),
  state("x-oferta-recusada", "offer", OFFERED, async (page) => {
    await page.evaluate(() => window.mock.service.refuseNext("invalid", "startUpdate"));
    await confirm(page);
    await page.getByText("A atualização não começou. Tente de novo.").waitFor();
  }),
  state("x-sem-conexao", "offer&offline", OFFERED, (page) => page.locator(".connection-banner").waitFor()),
  state("x-outra-etapa", "unknownPhase", "O FoldBots está sendo atualizado."),
  ended("x-terminou", "endedUnknown", "A última atualização terminou."),
  over("x-aviso-atras", "noticeBehind", "", (page) => page.locator(".strip").waitFor()),
  over("x-aviso-fila", "notice&devices=new", "", (page) => page.locator(".strip").waitFor()),
  over("x-troca-pedido", "changingAway", BENTO, async (page) => { await banded(page); await page.getByText("Ainda não dá para responder.").first().waitFor(); }),
];

/** What fills the page, the band and the strip most. */
export const FULLEST = ["oferta-espera", "oferta-mais", "oferta-confirma", "montando", "falhou-historico", "demora-conversa", "pronto-texto-confirma", "aviso-longo", "linha-nova"].map((name) => `update-${name}`);

/** Whole updates, on a phone and a desktop. */
export async function wholeUpdates(newPage, base) {
  const checks = [];
  const add = (label, actual, expected) => checks.push({ label, actual, expected });
  const open = async (width, height, query, hash) => {
    const page = await newPage(width, height, { day: UPDATE_DAY });
    const loads = { count: 0 };
    page.on("load", () => loads.count++);
    await page.goto(`${base}?scenario=busy&${query}${hash}`);
    await page.locator("h1").first().waitFor();
    return { page, loads };
  };
  const reaches = async (label, wait) => add(label, await wait.then(() => true, (error) => error.message.split("\n")[0]), true);
  const loadsAre = async (label, { page, loads }, count) => {
    for (let i = 0; i < 80 && loads.count < count; i++) await page.waitForTimeout(100);
    add(label, loads.count, count);
  };
  await Promise.all([[390, 844], [1440, 900]].map(async ([width, height]) => {
    const at = (what) => `a whole update at ${width}: ${what}`;
    await Promise.all([
      (async () => {
        const opened = await open(width, height, "update=offer&pace=1500", PAGE);
        const { page } = opened;
        await card(page, OFFERED);
        await page.getByRole("button", { name: "Atualizar", exact: true }).dblclick();
        await page.waitForTimeout(300);
        add(at("a double tap does not begin it"), await page.evaluate(() => window.mock.service.received("startUpdate").length), 0);
        await pressUntilDone(page, "Confirmar: atualizar", ARMED);
        for (const title of ["Baixando a versão nova.", "Montando a versão nova.", "Trocando de versão."]) await reaches(at(title), card(page, title));
        await reaches(at("the page comes back and says it"), card(page, "O FoldBots está na versão de 28 de dezembro."));
        await loadsAre(at("it loaded itself once"), opened, 2);
        await page.waitForTimeout(2500);
        add(at("and not again"), opened.loads.count, 2);
        add(at("the page of before says no more that it is offered"), await page.getByRole("button", { name: "Atualizar", exact: true }).count(), 0);
        await page.context().close();
      })(),
      (async () => {
        const opened = await open(width, height, "update=building", CORAL);
        const { page } = opened;
        await writes(page);
        await change(page);
        await page.locator(".band", { hasText: "O FoldBots foi atualizado" }).waitFor();
        await page.waitForTimeout(4000);
        add(at("a text that was not sent keeps the page"), [opened.loads.count, await field(page).inputValue()], [1, TEXT]);
        await page.evaluate(() => {
          window.mock.service.hold("postMessage");
          window.addEventListener("pagehide", () => sessionStorage.setItem("sent", JSON.stringify(window.mock.service.received("postMessage").map((c) => c.text))));
        });
        await field(page).press("Enter");
        await page.waitForTimeout(3000);
        add(at("a message without its answer keeps it too"), opened.loads.count, 1);
        await page.evaluate(() => window.mock.service.letGo());
        await loadsAre(at("once the service has the message, the page loads itself"), opened, 2);
        await reaches(at("and says so"), toast(page, "Pronto. O FoldBots está na versão de 28 de dezembro."));
        add(at("the service had the message before"), await page.evaluate(() => JSON.parse(sessionStorage.getItem("sent"))), [TEXT]);
        add(at("it is where it was"), await page.evaluate(() => window.location.hash), CORAL);
        await page.context().close();
      })(),
    ]);
  }));
  return checks;
}
