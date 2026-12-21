import type { BotActivity, CommandRefusal } from "../core/gaps.ts";

const plural = (n: number, one: string, other: string) => (n === 1 ? one : other);

/**
 * Every string the web app shows. Another language is another object of this type. A name passed
 * into a visible sentence arrives isolated (`isolate` in ui/text.tsx); one passed into a label
 * read aloud arrives as is.
 */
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
    activity: {
      waits: (name: string) => `${name} espera você`,
      work: (names: readonly string[]) =>
        names.length > 2 ? `${names.length} trabalham…` : names.length === 2 ? `${names.join(" e ")} trabalham…` : `${names.join("")} trabalha…`,
    },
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
    notSent: (reason: string) => `Não enviada. ${reason}`,
    dismiss: "Descartar",
    otherPerson: "Outra pessoa",
    unknownBot: "Bot desconhecido",
    unknownAuthor: "Autor desconhecido",
    said: (author: string, text: string) => `${author}: ${text}`,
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
    notAnswered: (reason: string) => `Sua resposta não foi aceita. ${reason}`,
    retry: "Tentar de novo",
  },
  refusal: {
    alreadyResolved: "O pedido já foi resolvido.",
    notFound: "O serviço não encontrou o destino.",
    invalid: "O serviço não aceitou o conteúdo.",
    notAllowed: "Você não tem permissão para isso.",
    busy: "O serviço está ocupado agora.",
  } satisfies Record<CommandRefusal, string>,
  bot: {
    details: (name: string) => `Sobre ${name}`,
    unnamed: "Bot sem nome",
    waitingSince: (time: string) => `Espera você desde ${time}`,
  },
};

export type Catalog = typeof ptBR;
