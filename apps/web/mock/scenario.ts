// The scripted scenario: three bots, unread messages, one pending request, a streamed reply,
// and the notice after time away. Times are relative to `now`.
import {
  AuthorizationId,
  BotId,
  ChannelId,
  MessageId,
  TaskId,
  Timestamp,
  type MessageAdded,
} from "@foldbots/client-contract";
import type { BotProfile, TimedMessage } from "../src/core/gaps.ts";
import type { MockSeed } from "./service.ts";

export type ScenarioName = "away" | "ordinary";

export const BENTO = BotId("bot-bento");
export const CORAL = BotId("bot-coral");
export const PIPA = BotId("bot-pipa");
export const channelOf = (botId: BotId) => ChannelId(`channel-${botId}`);
export const PENDING = AuthorizationId("authorization-heic-push");

export function scenario(name: ScenarioName, now: Date = new Date()): MockSeed {
  const ago = (minutes: number) => Timestamp(new Date(now.getTime() - minutes * 60_000).toISOString());
  let n = 0;
  // Seeds are written oldest first, and take their `seq` in that order.
  const said = (botId: BotId, minutes: number, text: string): TimedMessage => {
    const message: MessageAdded = {
      type: "messageAdded",
      messageId: MessageId(`message-seed-${n + 1}`),
      channelId: channelOf(botId),
      author: { kind: "bot", botId },
      text,
      attachments: [],
      editedAt: null,
      reactions: {},
    };
    return { seq: BigInt(++n), at: ago(minutes), message };
  };
  const away = name === "away";

  const bots: BotProfile[] = [
    { botId: BENTO, name: "Bento", role: "Compilação e versões", color: "peach", activity: away ? "awaitingApproval" : "done", pinned: true },
    { botId: CORAL, name: "Coral", role: "Triagem de issues", color: "mint", activity: away ? "working" : "idle", pinned: true },
    { botId: PIPA, name: "Pipa", role: "Testes do Android", color: "sky", activity: away ? "error" : "done", pinned: true },
  ];

  const messages: TimedMessage[] = [
    said(CORAL, 395, "Separei as 3 issues novas da noite."),
    said(BENTO, 348, "O teste de HEIC falhou no Linux com processador ARM de 64 bits."),
    said(CORAL, 128, "Rotulei as 3 issues e deixei um resumo em cada uma."),
    said(PIPA, 50, away ? "Dois testes falharam no Android." : "Os 38 testes passaram."),
    said(BENTO, 36, "Reproduzi a falha no torre. Troquei a recursão por uma fila em resize.rs."),
    said(BENTO, 4, "Os 212 testes passaram. Preciso enviar a correção para abrir o PR."),
  ];
  if (!away) messages.push(said(BENTO, 2, "Enviei a correção. Estou de olho no CI."));

  return {
    seq: 100n,
    space: { name: "Lume" },
    bots,
    channels: [
      { channelId: channelOf(BENTO), botId: BENTO, unread: away ? 2 : 1 },
      { channelId: channelOf(CORAL), botId: CORAL, unread: away ? 1 : 0 },
      { channelId: channelOf(PIPA), botId: PIPA, unread: 1 },
    ],
    messages,
    authorizations: away
      ? [
          {
            seq: BigInt(++n),
            at: ago(4),
            pending: {
              type: "authorizationPending",
              authorizationId: PENDING,
              taskId: TaskId("task-heic"),
              botId: BENTO,
              summary: "Posso enviar a correção de HEIC?",
            },
          },
        ]
      : [],
    away: away ? { since: ago(518), events: 6, failures: 1 } : null,
    replies: {
      [BENTO]: {
        message: "Certo. Assim que você responder ao pedido eu sigo com o envio.",
        approved: "Obrigado. Enviei a correção e abri o PR. Estou de olho no CI.",
        denied: "Tudo bem, não envio. A correção fica no branch até você decidir.",
      },
      [CORAL]: { message: "Combinado. Vou usar os rótulos bug, triagem e android nas próximas issues." },
      [PIPA]: { message: "Vou rodar os dois testes de novo com o emulador limpo e te conto o resultado." },
    },
  };
}

/** A run of 300 characters with no break opportunity. */
export const UNBROKEN = `--force-push-to=${"origin/main".repeat(26)}`.slice(0, 300);
/** A very long request, about 1600 characters of ordinary words. */
export const LONG_TEXT = Array.from({ length: 40 }, (_, i) => `Passo ${i + 1}: apagar o branch antigo e enviar outra vez.`).join(" ");
/** Text that tries to read as one of the app's labels by reversing what follows it. */
export const OVERRIDE = "\u202E44:70 odasivA";
export const HOSTILE_PENDING = AuthorizationId("authorization-hostile-long");

/**
 * Bots that choose hostile text: a request with an unbroken run, a very long request, a message
 * with a right-to-left override, names with invisible and control characters, and a name too long
 * for any row. Built on the return after time away.
 */
export function hostileScenario(now: Date = new Date()): MockSeed {
  const seed = scenario("away", now);
  const at = Timestamp(new Date(now.getTime() - 2 * 60_000).toISOString());
  const authorization = (seq: bigint, authorizationId: AuthorizationId, botId: BotId, summary: string) => ({
    seq,
    at,
    pending: { type: "authorizationPending" as const, authorizationId, taskId: TaskId(`task-${authorizationId}`), botId, summary },
  });
  const said = (seq: bigint, id: string, botId: BotId, text: string): TimedMessage => ({
    seq,
    at,
    message: { type: "messageAdded", messageId: MessageId(id), channelId: channelOf(botId), author: { kind: "bot", botId }, text, attachments: [], editedAt: null, reactions: {} },
  });
  return {
    ...seed,
    seq: 200n,
    bots: seed.bots.map((b) =>
      b.botId === BENTO
        ? { ...b, name: "Be\u200Bnto\u202E" }
        : b.botId === PIPA
          ? { ...b, name: `Pipa${"Andróide".repeat(10)}`, role: "Testes\u0007 do\u2028Android" }
          : b,
    ),
    messages: [
      ...seed.messages,
      said(150n, "message-hostile-override", BENTO, OVERRIDE),
      said(151n, "message-hostile-unbroken", BENTO, UNBROKEN),
      said(152n, "message-hostile-pipa", PIPA, UNBROKEN),
    ],
    authorizations: [
      authorization(160n, PENDING, BENTO, `Posso rodar ${UNBROKEN}?`),
      authorization(161n, HOSTILE_PENDING, CORAL, LONG_TEXT),
    ],
  };
}
