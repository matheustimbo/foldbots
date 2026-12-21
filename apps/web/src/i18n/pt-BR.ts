import type { BotActivity } from "../core/gaps.ts";

const plural = (n: number, one: string, other: string) => (n === 1 ? one : other);

/** Every string the web app shows. Another language is another object of this type. */
export const ptBR = {
  locale: "pt-BR",
  app: {
    connecting: "Conectando ao FoldBots…",
    unreachable: "Não foi possível falar com o serviço. Tentando de novo…",
    reconnecting: "Sem conexão. Tentando de novo…",
  },
  time: {
    yesterday: "ontem",
    today: "Hoje",
  },
  home: {
    pinned: "Bots fixados",
    waiting: "Esperam você",
    recent: "Recentes",
    requestCount: (n: number) => `${n} ${plural(n, "pedido", "pedidos")}`,
    unreadCount: (n: number) => `${n} ${plural(n, "não lida", "não lidas")}`,
    unreadLabel: (n: number) => `${n} ${plural(n, "mensagem não lida", "mensagens não lidas")}`,
    search: "Buscar ou chamar um bot com @",
    searchLabel: "Buscar bot",
    noMatch: (query: string) => `Nenhum bot com “${query}”.`,
    open: (name: string) => `Abrir conversa com ${name}`,
  },
  away: {
    since: (time: string) => `Desde ${time}`,
    summary: (events: number, failures: number) =>
      `${events} ${plural(events, "evento", "eventos")}, ${failures} ${plural(failures, "falha", "falhas")}`,
  },
  activity: {
    idle: "Livre",
    working: "Trabalhando",
    awaitingApproval: "Espera sua aprovação",
    asking: "Faz uma pergunta",
    done: "Concluiu",
    paused: "Em pausa",
    error: "Encontrou um erro",
    rateLimited: "Na fila do limite",
  } satisfies Record<BotActivity, string>,
  conversation: {
    back: "Voltar ao início",
    messages: (name: string) => `Mensagens com ${name}`,
    placeholder: (name: string) => `Mensagem para ${name}`,
    send: "Enviar mensagem",
    sending: "Enviando…",
    empty: "Nenhuma mensagem ainda.",
  },
  request: {
    asks: (name: string) => `${name} pede sua resposta`,
    kind: (n: number) => `${n} ${plural(n, "pedido de aprovação", "pedidos de aprovação")}`,
    seeAnswers: "Ver respostas",
    approve: "Aprovar",
    deny: "Negar",
    close: "Fechar",
    sending: "Enviando sua resposta…",
    answered: (approved: boolean) => (approved ? "Você aprovou" : "Você negou"),
  },
  bot: {
    details: (name: string) => `Sobre ${name}`,
    waitingSince: (time: string) => `Espera você desde ${time}`,
  },
};

export type Catalog = typeof ptBR;
