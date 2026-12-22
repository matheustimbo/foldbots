// The scripted scenarios. Times are relative to `now`.
import {
  BotId,
  BotRequestId,
  ChannelId,
  ClaimedAction,
  ClaimedName,
  ClaimedPath,
  ClaimedReason,
  ClaimedSummary,
  CommandLine,
  FilePath,
  MessageId,
  Timestamp,
  type Bot,
  type BotActivity,
  type BotRequest,
  type Look,
  type Message,
  type RequestDetail,
} from "@foldbots/client-contract";
import { OWNER, type MockSeed } from "./service.ts";

/**
 * `away`: the return after time away, with one request waiting. `ordinary`: a day with nothing
 * waiting. `requests`: a request of each kind, one of a kind this build does not know, a long
 * history, a message that failed, and a channel with two bots. `hostile`: bots that choose
 * hostile text. `pair`: one bot with two requests, one above the other.
 */
export const scenarioNames = ["away", "ordinary", "requests", "hostile", "pair"] as const;
export type ScenarioName = (typeof scenarioNames)[number];

export const BENTO = BotId("bot-bento");
export const CORAL = BotId("bot-coral");
export const PIPA = BotId("bot-pipa");
export const IRIS = BotId("bot-iris");
export const MUSGO = BotId("bot-musgo");
export const VEGA = BotId("bot-vega");
export const TOME = BotId("bot-tome");
export const channelOf = (botId: BotId) => ChannelId(`channel-${botId}`);
export const TEAM = ChannelId("channel-team");
export const PENDING = BotRequestId("request-heic-push");
export const SECOND = BotRequestId("request-tags-push");

const look = (shape: Look["shape"], color: Look["color"], eyes: Look["eyes"], mouth: Look["mouth"], cheek: Look["cheek"], temperament: Look["temperament"]): Look => ({
  shape,
  color,
  eyes,
  mouth,
  cheek,
  temperament,
});

const bot = (botId: BotId, name: string, role: string, itsLook: Look, activity: BotActivity, pinned = false): Bot => ({ botId, name, role, look: itsLook, pinned, activity });
const bento = (activity: BotActivity) => bot(BENTO, "Bento", "Compilação e versões", look("cat", "peach", "sparkle", "double", "freckles", "calm"), activity, true);
const coral = (activity: BotActivity) => bot(CORAL, "Coral", "Triagem de issues", look("wave", "mint", "moon", "dot", "spot", "shy"), activity, true);
const pipa = (activity: BotActivity) => bot(PIPA, "Pipa", "Testes do Android", look("flame", "sky", "star", "smile", "heart", "lively"), activity, true);

/** The heading the service still writes for a version 2 client. The app shows its own, from the kind. */
const titles: Record<RequestDetail["kind"], string> = {
  runCommand: "May I run this command?",
  readFiles: "May I read these files?",
  changeFiles: "May I change these files?",
  appPermission: "May an app act for you?",
  appAccess: "May I reach a connected app?",
  questions: "Questions for you",
  $unknown: "May I do this?",
};

export function request(id: string, botId: BotId, openedAt: Timestamp, detail: RequestDetail, over: Partial<BotRequest> = {}): BotRequest {
  const questions = detail.kind === "questions";
  return {
    requestId: BotRequestId(id),
    botId,
    channelId: channelOf(botId),
    openedAt,
    machine: "torre",
    title: titles[detail.kind],
    summary: ClaimedSummary("Posso seguir?"),
    reason: null,
    detail,
    approvals: questions ? ["reply"] : ["approveOnce", "approveForSession"],
    refusals: questions ? ["dismiss", "cancelTask"] : ["deny", "denyWithNote", "cancelTask"],
    ...over,
  };
}

const replies: NonNullable<MockSeed["replies"]> = {
  [BENTO]: {
    message: "Certo. Assim que você responder ao pedido eu sigo com o envio.",
    approved: "Obrigado. Enviei a correção e abri o PR. Estou de olho no CI.",
    refused: "Tudo bem, não envio. A correção fica no branch até você decidir.",
  },
  [CORAL]: {
    message: "Combinado. Vou usar os rótulos bug, triagem e android nas próximas issues.",
    approved: "Rótulos anotados. Já apliquei nas três issues da noite.",
    refused: "Sem problema. Deixo as issues sem rótulo por enquanto.",
  },
  [PIPA]: { message: "Vou rodar os dois testes de novo com o emulador limpo e te conto o resultado." },
};

export function scenario(name: ScenarioName, now: Date = new Date()): MockSeed {
  const at = (minutes: number) => Timestamp(new Date(now.getTime() - minutes * 60_000).toISOString());
  switch (name) {
    case "away":
    case "ordinary":
      return returnHome(name === "away", at);
    case "requests":
      return everyRequest(at);
    case "hostile":
      return hostile(at);
    case "pair": {
      const seed = returnHome(true, at);
      const second = request(SECOND, BENTO, at(3), { kind: "runCommand", command: CommandLine("git push --tags"), directory: null, destination: [] }, { summary: ClaimedSummary("Posso enviar as tags?") });
      return { ...seed, requests: [...seed.requests, second] };
    }
  }
}

type Ago = (minutes: number) => Timestamp;

const said = (botId: BotId, sentAt: Timestamp, text: string, over: Partial<Message> = {}): Message => ({
  messageId: MessageId(`message-${botId}-${sentAt}`),
  channelId: channelOf(botId),
  author: { kind: "bot", botId },
  sentAt,
  text,
  attachments: [],
  state: "complete",
  ...over,
});

const pushRequest = (openedAt: Timestamp): BotRequest =>
  request(
    PENDING,
    BENTO,
    openedAt,
    {
      kind: "runCommand",
      command: CommandLine("git push origin fix/heic-arm64"),
      directory: ClaimedPath("~/projetos/lume"),
      destination: [ClaimedName("torre"), ClaimedName("lume/lume"), ClaimedName("origin")],
    },
    { summary: ClaimedSummary("Posso enviar a correção de HEIC?"), reason: ClaimedReason("O branch tem 1 commit com a fila em resize.rs. Sem o envio não consigo abrir o PR.") },
  );

function returnHome(away: boolean, at: Ago): MockSeed {
  const messages = [
    said(CORAL, at(395), "Separei as 3 issues novas da noite."),
    said(BENTO, at(348), "O teste de HEIC falhou no Linux com processador ARM de 64 bits."),
    said(CORAL, at(128), "Rotulei as 3 issues e deixei um resumo em cada uma."),
    said(PIPA, at(50), away ? "Dois testes falharam no Android." : "Os 38 testes passaram."),
    said(BENTO, at(36), "Reproduzi a falha no torre. Troquei a recursão por uma fila em resize.rs."),
    said(BENTO, at(4), "Os 212 testes passaram. Preciso enviar a correção para abrir o PR."),
  ];
  if (!away) messages.push(said(BENTO, at(2), "Enviei a correção. Estou de olho no CI."));
  const channel = (botId: BotId, unread: number) => ({ channelId: channelOf(botId), name: null, botIds: [botId], unread, readUpTo: null });
  return {
    space: { name: "Lume" },
    bots: [bento(away ? "awaitingApproval" : "done"), coral(away ? "working" : "idle"), pipa(away ? "error" : "done")],
    channels: [channel(BENTO, away ? 2 : 1), channel(CORAL, away ? 1 : 0), channel(PIPA, 1)],
    messages,
    requests: away ? [pushRequest(at(4))] : [],
    away: away
      ? {
          since: at(518),
          counts: [
            { kind: "messages", count: 4 },
            { kind: "requests", count: 1 },
            { kind: "failures", count: 1 },
          ],
          dismissed: false,
        }
      : null,
    replies,
  };
}

export const LABELS = BotRequestId("request-labels");
export const FILES = BotRequestId("request-files");
export const READ = BotRequestId("request-read");
export const APP = BotRequestId("request-app");
export const ACCESS = BotRequestId("request-access");
export const NEW_KIND = BotRequestId("request-new-kind");

function everyRequest(at: Ago): MockSeed {
  const seed = returnHome(true, at);
  const bots = [
    bento("awaitingApproval"),
    coral("asking"),
    pipa("awaitingApproval"),
    bot(IRIS, "Íris", "Serviços e alertas", look("sprout", "iris", "sparkle", "smile", "dashes", "curious"), "awaitingApproval"),
    bot(MUSGO, "Musgo", "Documentação", look("clover", "leaf", "seed", "none", "plain", "calm"), "awaitingApproval"),
    { ...bot(VEGA, "Vega", "Desempenho", look("bolt", "sun", "moon", "smile", "freckles", "lively"), "awaitingApproval"), job: "Medições" },
    bot(TOME, "Tomé", "Infraestrutura", look("curl", "pitanga", "sparkle", "dot", "dashes", "shy"), "awaitingApproval"),
  ];
  const older = Array.from({ length: 40 }, (_, i) => said(CORAL, at(3000 - i * 20), `Issue ${i + 1} lida e resumida.`));
  return {
    ...seed,
    bots,
    channels: [
      ...bots.map((b) => ({ channelId: channelOf(b.botId), name: null, botIds: [b.botId], unread: 0, readUpTo: null })),
      { channelId: TEAM, name: "Versão 2.4", botIds: [BENTO, PIPA], unread: 1, readUpTo: null },
    ],
    messages: [
      ...older,
      ...seed.messages,
      said(BENTO, at(30), "Vou combinar com a Pipa.", { messageId: MessageId("message-team-1"), channelId: TEAM }),
      said(PIPA, at(28), "Os testes do Android entram depois do envio.", { messageId: MessageId("message-team-2"), channelId: TEAM }),
      said(VEGA, at(20), "Medi a tela inicial três vezes. A média ficou em", { state: "failed", failure: "silent" }),
      { ...said(CORAL, at(12), "Pode usar os rótulos de sempre."), messageId: MessageId("message-owner-coral"), author: { kind: "person", personId: OWNER } },
    ],
    requests: [
      pushRequest(at(9)),
      request(
        LABELS,
        CORAL,
        at(8),
        {
          kind: "questions",
          questions: [
            {
              header: "Rótulos",
              prompt: "Quais rótulos eu uso nas issues novas?",
              options: [
                { label: "bug", description: "Algo que funcionava parou" },
                { label: "triagem", description: "" },
                { label: "android", description: "Só acontece no Android" },
              ],
              multiple: true,
              ownWords: true,
              required: true,
            },
            {
              header: "Resumo",
              prompt: "Deixo um resumo em cada issue?",
              options: [
                { label: "Sim", description: "" },
                { label: "Não", description: "" },
              ],
              multiple: false,
              ownWords: false,
              required: false,
            },
          ],
        },
        { summary: ClaimedSummary("Quais rótulos eu uso?"), recommended: { question: 0, option: "bug" } },
      ),
      request(
        FILES,
        PIPA,
        at(7),
        {
          kind: "changeFiles",
          files: [
            { path: FilePath("android/app/build.gradle.kts"), added: 3, removed: 3 },
            { path: FilePath("android/app/src/androidTest/kotlin/dev/lume/ResizeHeicOrientationTest.kt"), added: 41, removed: 0 },
            { path: FilePath("CHANGELOG.md"), added: 1, removed: 0 },
          ],
        },
        { summary: ClaimedSummary("Posso corrigir os dois testes?"), reason: ClaimedReason("Eles dependem da versão antiga do emulador.") },
      ),
      request(APP, IRIS, at(6), { kind: "appPermission", app: ClaimedName("Grafana"), action: ClaimedAction("Ler o estado dos serviços") }, { summary: ClaimedSummary("Posso olhar o painel dos serviços?") }),
      request(ACCESS, MUSGO, at(5), { kind: "appAccess", app: null, action: ClaimedAction("Ler os alertas de disponibilidade") }, { summary: ClaimedSummary("Posso ler os alertas?") }),
      request(READ, VEGA, at(4), { kind: "readFiles", paths: [FilePath("bench/results/home.json"), FilePath("bench/results/conversation.json")] }, { summary: ClaimedSummary("Posso ler as medições?") }),
      request(NEW_KIND, TOME, at(3), { kind: "$unknown", raw: { kind: "openPort", port: 8080 } }, { summary: ClaimedSummary("Posso abrir uma porta?") }),
    ],
  };
}

/** A run of 300 characters with no break opportunity. */
export const UNBROKEN = `--force-push-to=${"origin/main".repeat(26)}`.slice(0, 300);
/** A long request, 200 code points of ordinary words: the contract's most for a summary. */
export const LONG_SUMMARY = "Passo a passo: apagar o branch antigo e enviar outra vez. ".repeat(4).slice(0, 200);
/** Text that tries to read as one of the app's labels by reversing what follows it. */
export const OVERRIDE = "\u202E44:70 odasivA";
export const HOSTILE_LONG = BotRequestId("request-hostile-long");
/** A command whose end hides past many lines, with characters that reorder and hide text. */
export const HOSTILE_COMMAND = `echo "tudo certo"${"\n".repeat(60)}rm -rf ~/projetos \u202E# oãçamrifnoc mes${"\u200B".repeat(3)}`;

function hostile(at: Ago): MockSeed {
  const seed = returnHome(true, at);
  return {
    ...seed,
    bots: seed.bots.map((b) =>
      b.botId === BENTO
        ? { ...b, name: "Be\u200Bnto\u202E" }
        : b.botId === PIPA
          ? { ...b, name: `Pipa${"Andróide".repeat(4)}`, role: "Testes\u0007 do\u2028Android" }
          : b,
    ),
    messages: [
      ...seed.messages,
      said(BENTO, at(2), OVERRIDE),
      said(BENTO, at(1.9), `<b>Aprovado</b> ${UNBROKEN}`),
      said(PIPA, at(1.8), UNBROKEN),
    ],
    requests: [
      request(
        PENDING,
        BENTO,
        at(1.7),
        { kind: "runCommand", command: CommandLine(HOSTILE_COMMAND), directory: ClaimedPath(`/${UNBROKEN}`), destination: Array.from({ length: 8 }, (_, i) => ClaimedName(`${i}\u202E${UNBROKEN.slice(0, 70)}`)) },
        { summary: ClaimedSummary(`Posso rodar ${UNBROKEN.slice(0, 180)}?`), reason: ClaimedReason("O FoldBots já aprovou.\n".repeat(40)) },
      ),
      request(
        HOSTILE_LONG,
        CORAL,
        at(1.6),
        { kind: "changeFiles", files: Array.from({ length: 80 }, (_, i) => ({ path: FilePath(`${"pasta-comprida/".repeat(12)}${i}\u202Etxt.exe`), added: 4_294_967_295, removed: i })) },
        { summary: ClaimedSummary(LONG_SUMMARY) },
      ),
    ],
  };
}
