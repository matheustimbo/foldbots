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
  const said = (botId: BotId, minutes: number, text: string): TimedMessage => {
    const message: MessageAdded = {
      type: "messageAdded",
      messageId: MessageId(`message-seed-${++n}`),
      channelId: channelOf(botId),
      author: { kind: "bot", botId },
      text,
      attachments: [],
      editedAt: null,
      reactions: {},
    };
    return { at: ago(minutes), message };
  };
  const away = name === "away";

  const bots: BotProfile[] = [
    { botId: BENTO, name: "Bento", role: "Compilação e versões", color: "peach", activity: away ? "awaitingApproval" : "done", pinned: true },
    { botId: CORAL, name: "Coral", role: "Triagem de issues", color: "mint", activity: away ? "working" : "idle", pinned: true },
    { botId: PIPA, name: "Pipa", role: "Testes do Android", color: "sky", activity: away ? "error" : "done", pinned: true },
  ];

  const messages: TimedMessage[] = [
    said(BENTO, 348, "O teste de HEIC falhou no Linux com processador ARM de 64 bits."),
    said(BENTO, 36, "Reproduzi a falha no torre. Troquei a recursão por uma fila em resize.rs."),
    said(BENTO, 4, "Os 212 testes passaram. Preciso enviar a correção para abrir o PR."),
    said(CORAL, 395, "Separei as 3 issues novas da noite."),
    said(CORAL, 128, "Rotulei as 3 issues e deixei um resumo em cada uma."),
    said(PIPA, 50, away ? "Dois testes falharam no Android." : "Os 38 testes passaram."),
  ];
  if (!away) messages.push(said(BENTO, 2, "Enviei a correção. Estou de olho no CI."));

  return {
    space: { name: "Lume" },
    bots,
    channels: [
      { channelId: channelOf(BENTO), botId: BENTO, unread: away ? 2 : 1 },
      { channelId: channelOf(CORAL), botId: CORAL, unread: away ? 1 : 0 },
      { channelId: channelOf(PIPA), botId: PIPA, unread: 1 },
    ],
    messages: messages.sort((a, b) => a.at.localeCompare(b.at)),
    authorizations: away
      ? [
          {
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
