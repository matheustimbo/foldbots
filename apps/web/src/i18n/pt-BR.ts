import type { AwayKind, BotActivity, CommandRejection, FailureReason, RequestAnswer, RequestKind } from "@foldbots/client-contract";

const plural = (n: number, one: string, other: string) => (n === 1 ? one : other);
const count = (n: number, one: string, other: string) => `${n} ${plural(n, one, other)}`;

/** The values of an open enum that this build knows. A new one does not compile until it has its words. */
type Known<T> = Extract<T, string>;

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
    tooManyConnections: "O serviço já tem todas as conexões que aceita. Feche outra aba do FoldBots. Tentando de novo…",
    /** Before the owner tries: what stopped, what to do, and that it takes no message. */
    spaceFull:
      "O espaço está cheio. Nem as suas mensagens nem as dos bots entram até haver lugar. Para abrir lugar, aumente o limite de armazenamento na configuração do serviço e inicie o serviço de novo. Você ainda pode ler e responder aos pedidos.",
    outdated: "Esta versão do FoldBots ficou antiga para o serviço. Recarregue a página para usar a nova.",
    reload: "Recarregar",
    noAddress: "Esta instalação não diz onde está o serviço do FoldBots.",
  },
  time: {
    yesterday: "ontem",
    today: "Hoje",
  },
  home: {
    pinned: "Bots fixados",
    waiting: "Esperam você",
    recent: "Recentes",
    requestCount: (n: number) => count(n, "pedido", "pedidos"),
    unreadCount: (n: number) => count(n, "não lida", "não lidas"),
    unreadLabel: (n: number) => count(n, "mensagem não lida", "mensagens não lidas"),
    search: "Buscar ou chamar um bot com @",
    searchLabel: "Buscar bot",
    noMatch: (query: string) => `Nenhum bot com “${query}”.`,
    open: (name: string) => `Abrir conversa com ${name}`,
  },
  away: {
    since: (time: string) => `Desde ${time}`,
    dismiss: "Dispensar o aviso",
    counts: {
      messages: (n: number) => count(n, "mensagem", "mensagens"),
      requests: (n: number) => count(n, "pedido", "pedidos"),
      tasksFinished: (n: number) => count(n, "tarefa concluída", "tarefas concluídas"),
      failures: (n: number) => count(n, "falha", "falhas"),
    } satisfies Record<Known<AwayKind>, (n: number) => string>,
    /** Kinds of event this build does not know. */
    others: (n: number) => count(n, "outro evento", "outros eventos"),
  },
  activity: {
    idle: "Livre",
    thinking: "Pensando",
    working: "Trabalhando",
    writing: "Escrevendo",
    awaitingApproval: "Espera sua aprovação",
    asking: "Faz uma pergunta",
    done: "Concluiu",
    paused: "Em pausa",
    error: "Encontrou um erro",
    rateLimited: "Na fila do limite",
  } satisfies Record<Known<BotActivity>, string>,
  /** An activity this build cannot name. */
  unknownActivity: "Em atividade",
  conversation: {
    back: "Voltar ao início",
    messages: (name: string) => `Mensagens com ${name}`,
    placeholder: (name: string) => `Mensagem para ${name}`,
    send: "Enviar mensagem",
    sending: "Enviando…",
    split: (n: number) => `Seu texto passou do tamanho de uma mensagem e vai em ${n} partes.`,
    empty: "Nenhuma mensagem ainda.",
    loading: "Buscando as mensagens…",
    older: "Ver mensagens anteriores",
    notRead: (reason: string) => `As mensagens não vieram. ${reason}`,
    notSent: (reason: string) => `Não enviada. ${reason}`,
    retry: "Tentar de novo",
    dismiss: "Descartar",
    writing: "Escrevendo…",
    /** Also for a reason this build does not know, or that the service did not say. */
    failed: "Parou antes de terminar esta mensagem.",
    failedWhy: {
      stopped: "O bot parou de trabalhar.",
      spaceFull: "O espaço está cheio.",
      tooLong: "A mensagem passou do tamanho que o serviço aceita.",
      unreadable: "O serviço não conseguiu ler o que o bot escreveu.",
      silent: "O bot ficou tempo demais sem escrever.",
      serviceRestarted: "O serviço parou e começou de novo.",
    } satisfies Record<Known<FailureReason>, string>,
    attachments: (n: number) => `${count(n, "anexo", "anexos")} que esta versão ainda não abre`,
    otherPerson: "Outra pessoa",
    unknownBot: "Bot desconhecido",
    unknownAuthor: "Autor desconhecido",
    said: (author: string, text: string) => `${author}: ${text}`,
  },
  channel: {
    unnamed: "Canal sem nome",
    named: (name: string) => `#${name}`,
    members: (n: number) => `Você e ${count(n, "bot", "bots")}`,
    details: (name: string) => `Sobre ${name}`,
  },
  request: {
    asks: (name: string) => `${name} pede sua resposta`,
    says: (name: string) => `${name} diz`,
    heading: {
      runCommand: "Posso rodar este comando?",
      readFiles: "Posso ler estes arquivos?",
      changeFiles: "Posso mudar estes arquivos?",
      appPermission: "Posso usar este app?",
      appAccess: "Posso acessar este app?",
      questions: "Preciso de uma resposta sua",
    } satisfies Record<Known<RequestKind>, string>,
    /** A kind this build does not know, or that an older service does not say. */
    unknownHeading: "Preciso de uma decisão sua",
    seeAnswers: "Ver respostas",
    close: "Fechar",
    loading: "Buscando o pedido inteiro…",
    notRead: (reason: string) => `O pedido inteiro não veio. ${reason}`,
    retry: "Tentar de novo",
    detail: (name: string) => `O que ${name} pede, inteiro`,
    readToEnd: "Veja o pedido inteiro, do começo ao fim, para poder aprovar.",
    answerToEnd: "Veja o pedido inteiro, do começo ao fim, para poder responder.",
    offline: "Sem conexão. Para aprovar, o pedido precisa ser lido de novo quando ela voltar.",
    offlineReply: "Sem conexão. Para responder, o pedido precisa ser lido de novo quando ela voltar.",
    command: "Comando que vai rodar",
    reads: (n: number) => count(n, "arquivo que vai ser lido", "arquivos que vão ser lidos"),
    changes: (n: number) => count(n, "arquivo que vai mudar", "arquivos que vão mudar"),
    lines: (added: number, removed: number) => `${count(added, "linha a mais", "linhas a mais")}, ${count(removed, "linha a menos", "linhas a menos")}`,
    claims: { directory: "Pasta", destination: "Destino", reason: "Motivo", app: "App", use: "O que quer fazer", access: "O que quer acessar" },
    noApp: "Não disse qual",
    unknownKind: "Esta versão do FoldBots não conhece este tipo de pedido e não consegue mostrar tudo o que ele pede. Por isso você só pode recusar.",
    approve: { approveOnce: "Aprovar", approveForSession: "Aprovar nesta sessão", reply: "Enviar resposta" },
    refuse: { deny: "Negar", denyWithNote: "Negar com um recado", cancelTask: "Cancelar a tarefa", dismiss: "Dispensar a pergunta" },
    note: (name: string) => `Recado para ${name}`,
    sendNote: "Negar e enviar o recado",
    noNote: "Voltar às respostas",
    sending: "Enviando sua resposta…",
    accepted: "Resposta enviada",
    notAnswered: (reason: string) => `Sua resposta não foi aceita. ${reason}`,
    many: "Escolha uma ou mais",
    one: "Escolha uma",
    optional: "Pode ficar sem resposta",
    clear: "Limpar a escolha",
    recommended: "Recomendada pelo bot",
    ownWords: "Outra resposta…",
    ownWordsLabel: (question: string) => `Outra resposta para: ${question}`,
    mustAnswer: "Falta responder esta pergunta.",
  },
  ended: {
    here: {
      approveOnce: "Você aprovou",
      approveForSession: "Você aprovou nesta sessão",
      reply: "Você respondeu",
      deny: "Você negou",
      denyWithNote: "Você negou com um recado",
      cancelTask: "Você cancelou a tarefa",
      dismiss: "Você dispensou a pergunta",
    } satisfies Record<Known<RequestAnswer>, string>,
    unknownAnswer: "Você respondeu de um jeito que esta versão não conhece",
    elsewhere: (sentence: string) => `${sentence} em outro aparelho`,
    outside: (sentence: string) => `${sentence} fora do FoldBots`,
    expired: "O prazo do pedido acabou",
    withdrawn: "O bot retirou o pedido",
    taskCancelled: "A tarefa foi cancelada",
    unknown: "O pedido terminou de um jeito que esta versão não conhece",
    missed: "O pedido terminou enquanto você estava sem conexão",
    /** Too many ended after it for this client to remember how. */
    forgotten: "Este pedido já terminou",
  },
  refusal: {
    unknownCommand: "O serviço não conhece essa ação.",
    unsupportedVersion: "Esta versão do FoldBots ficou antiga para o serviço.",
    helloFirst: "A conexão com o serviço ainda não estava pronta.",
    notFound: "O serviço não encontrou o destino.",
    notOffered: "Esse pedido não aceita essa resposta.",
    requestEnded: "O pedido já tinha terminado.",
    notShown: "O serviço precisa que você leia o pedido de novo antes de aprovar.",
    idReused: "O serviço confundiu essa ação com outra.",
    invalid: "O serviço não aceitou o conteúdo.",
    busy: "O serviço está ocupado agora.",
    spaceFull: "O espaço está cheio. O texto continua aqui para você enviar quando houver lugar.",
    tooManyDevices: "Já há 32 aparelhos autorizados. Remova um para autorizar outro.",
    undecodable: "O serviço não conseguiu ler o que foi enviado.",
    unknownReply: "O serviço respondeu algo que esta versão não conhece.",
  } satisfies Record<Known<CommandRejection> | "undecodable" | "unknownReply", string>,
  /** A reason this build does not know. */
  unknownRefusal: "O serviço recusou por um motivo que esta versão não conhece.",
  bot: {
    details: (name: string) => `Sobre ${name}`,
    unnamed: "Bot sem nome",
    waiting: "Espera sua resposta",
    waitingSince: (time: string) => `Espera você desde ${time}`,
  },
};

export type Catalog = typeof ptBR;
