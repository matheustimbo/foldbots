import type { AwayKind, BotActivity, CommandRejection, EntryRefusal, FailureReason, RequestAnswer, RequestKind } from "@foldbots/client-contract";

const plural = (n: number, one: string, other: string) => (n === 1 ? one : other);
const count = (n: number, one: string, other: string) => `${n} ${plural(n, one, other)}`;

/**
 * How the owner makes a link on the computer. The service runs as one of several programs, so no name is said:
 * each takes its own command with one more word. It is a way and not the only one.
 */
const makeLink = "Para gerar um link no computador do FoldBots, repita o comando que inicia o serviço com a palavra pair no fim.";

const seeDevices = "No computador do FoldBots, repita o comando que inicia o serviço com a palavra devices no fim para ver os aparelhos, e com remove e o id para remover";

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
    unreachable: "Não foi possível falar com o serviço. Tentando de novo… Veja se o computador do FoldBots está ligado e, se você está em outro aparelho, se o Tailscale está ativo nele.",
    reconnecting: "Sem conexão. Tentando de novo…",
    tooManyConnections: "O serviço já tem todas as conexões que aceita. Feche outra aba do FoldBots. Tentando de novo…",
    /** Before the owner tries: what stopped, what to do, and that it takes no message. */
    spaceFull:
      "O espaço está cheio. Nem as suas mensagens nem as dos bots entram até haver lugar. Para abrir lugar, aumente o limite de armazenamento na configuração do serviço e inicie o serviço de novo. Você ainda pode ler e responder aos pedidos.",
    outdated: "Esta versão do FoldBots ficou antiga para o serviço. Recarregue a página para usar a nova.",
    reload: "Recarregar",
    noAddress: "Esta instalação não diz onde está o serviço do FoldBots.",
  },
  /** What the page says of this device instead of the space. */
  entry: {
    pairing: "Autorizando este aparelho…",
    paired: (name: string) => `Pronto. Este aparelho foi autorizado como ${name}.`,
    alreadyIn: "Este aparelho já estava autorizado e não precisou deste link.",
    refused: {
      notPaired: `Este aparelho ainda não foi autorizado. Abra aqui um link de autorização. ${makeLink}`,
      linkUnknown: "Este link não vale. Copie o link inteiro, ou gere outro e abra aqui.",
      linkUsed:
        `Este link já foi usado. Se não foi você, outro aparelho entrou com ele. ${seeDevices} o que você não reconhecer. Para autorizar este aparelho, gere outro link.`,
      linkExpired: `Este link não vale mais. Ele venceu, foi cancelado ou deu lugar a um mais novo. Abra aqui um link novo. ${makeLink}`,
      tooManyDevices: `Já há 32 aparelhos autorizados. Remova um e abra o link de novo. ${seeDevices} um.`,
      tooManyAttempts: "Muitas tentativas. Confira se o link está inteiro, ou gere outro e abra aqui.",
      invalid: `O serviço não entendeu o pedido deste aparelho, que segue sem autorização. Recarregue a página e abra um link novo. ${makeLink}`,
      deviceRemoved: `Este aparelho foi removido. Para voltar, abra aqui um link novo. ${makeLink}`,
      deviceExpired: `Este aparelho ficou 90 dias sem uso e precisa ser autorizado de novo. Abra aqui um link novo. ${makeLink}`,
      notKept:
        "Este navegador não guardou o que identifica este aparelho, e sem isso ele não entra. Se a janela é anônima, use uma comum. Se não é, permita que este endereço guarde dados. Depois recarregue a página, ou abra de novo o link.",
    } satisfies Record<Known<EntryRefusal> | "notKept", string>,
    /** After one of these, when the page held something. */
    lostText: "O que você escreveu e não enviou se perdeu.",
  },
  /** What this device calls itself in the list of devices, at most 40 characters. */
  device: {
    named: (browser: string, system: string) => `${browser} no ${system}`,
    browser: "Navegador",
  },
  time: {
    now: "agora",
    minutesAgo: (n: number) => `há ${n} min`,
    since: (time: string) => `desde ${time}`,
    yesterday: "ontem",
    /** The same day, alone on its line. */
    yesterdayLabel: "Ontem",
    today: "Hoje",
  },
  names: {
    two: (first: string, second: string) => `${first} e ${second}`,
    more: (first: string, others: number) => `${first} e mais ${others}`,
  },
  places: {
    label: "Lugares",
    bots: "Bots",
    tasks: "Tarefas",
    routines: "Rotinas",
    library: "Biblioteca",
    newRequest: "Novo pedido",
    waiting: (n: number) => `${n} ${plural(n, "precisa", "precisam")} de você`,
    notYet: (place: string) => `${place}: ainda não existe nesta versão.`,
  },
  home: {
    waiting: "Precisam de você",
    noneWaiting: "Ninguém precisa de você agora.",
    working: "Trabalhando",
    talks: "Conversas",
    question: "Pergunta",
    stopped: "Parou",
    finished: "Terminou",
    finishedCount: (n: number) => count(n, "terminou", "terminaram"),
    requestCount: (n: number) => count(n, "pedido", "pedidos"),
    newCount: (n: number) => count(n, "nova", "novas"),
    unreadLabel: (n: number) => count(n, "mensagem não lida", "mensagens não lidas"),
    you: (text: string) => `Você: ${text}`,
    /** What a bot asks, in the channel where it asks. */
    inChannel: (channel: string, text: string) => `${channel}: ${text}`,
    openSearch: "Buscar",
    closeSearch: "Fechar a busca",
    search: "Buscar bot ou canal",
    noMatch: (query: string) => `Nenhum bot ou canal com “${query}”.`,
  },
  theme: {
    label: "Tema escuro",
    dark: "Escuro",
    blue: "Azul",
    follows: "O app fica claro ou escuro junto com o aparelho. Aqui você escolhe qual escuro usar.",
  },
  /** Beside the list, with no conversation open. `names` arrive isolated. */
  empty: {
    label: "Nenhuma conversa aberta",
    waiting: (names: string, n: number) => (n > 2 ? `${n} bots precisam de você.` : `${names} ${plural(n, "precisa", "precisam")} de você.`),
    chooseWaiting: (n: number) => plural(n, "Abra a conversa para ver o pedido.", "Escolha um deles para abrir a conversa."),
    choose: "Escolha alguém na lista para conversar.",
    working: (names: string, n: number) => `${names} ${plural(n, "está", "estão")} trabalhando.`,
    keys: "No teclado, as setas andam na lista e Enter abre.",
    open: (name: string) => `Abrir a conversa com ${name}`,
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
    awaitingApproval: "Espera sua resposta",
    asking: "Espera sua resposta",
    done: "Terminou",
    paused: "Em pausa",
    error: "Parou",
    rateLimited: "Na fila",
  } satisfies Record<Known<BotActivity>, string>,
  /** An activity this build cannot name. */
  unknownActivity: "Em atividade",
  conversation: {
    back: "Voltar ao início",
    messages: (name: string) => `Mensagens com ${name}`,
    orInWords: "Ou responda com suas palavras",
    /** The field's name, while what is written in it answers this question. */
    answerTo: (question: string) => `Responder com suas palavras: ${question}`,
    /** Over the field, while what is written in it answers a request. `bot` arrives isolated. */
    answering: (bot: string) => `Resposta para ${bot}:`,
    /** In the field, while a request waits and what is written does not answer it. The second is read aloud after the first. */
    goesAsMessage: "Vai como mensagem.",
    notAnAnswer: "Nenhum pedido recebe este texto.",
    writeMessage: "Escrever uma mensagem",
    /** The request that the text answered waits no more. */
    answerGone: (why: string) => `${why}. O seu texto continua aqui.`,
    /** After the owner tried to send it all the same, beside `sendAsMessage`. */
    nothingSent: "Nada foi enviado.",
    noLongerWaits: "O pedido não espera mais resposta",
    questionChanged: "A pergunta mudou",
    sendAsMessage: "Enviar como mensagem",
    /** What arrived under the part of the conversation on screen. It goes there. */
    news: { request: "Chegou outro pedido", message: "Chegou mensagem nova" },
    /** The field could not send the answer: another request was answered a moment ago. */
    answerAgain: "A resposta não saiu. O texto continua aqui: envie de novo em um instante.",
    tooLongAnswer: (max: string) => `Uma resposta vai até ${max} caracteres. O texto continua aqui para você encurtar.`,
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
    members: (n: number) => (n === 0 ? "Só você" : `Você e mais ${count(n, "bot", "bots")}`),
    here: "Quem está aqui",
  },
  request: {
    /** Before the name of the bot that asks. */
    from: "Pedido de",
    stopped: "Tarefa interrompida",
    machine: (name: string) => `No computador ${name}`,
    says: (name: string) => `${name} diz`,
    heading: {
      runCommand: "Posso rodar este comando?",
      readFiles: "Posso ler estes arquivos?",
      changeFiles: "Posso mudar estes arquivos?",
      appPermission: "Posso usar este app?",
      appAccess: "Posso acessar este app?",
    } satisfies Record<Exclude<Known<RequestKind>, "questions">, string>,
    /** A kind this build does not know, or that an older service does not say. */
    unknownHeading: "Preciso de uma decisão sua",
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
    /** What each answer does, beside the conversation. */
    does: {
      approveOnce: "Libera só este pedido.",
      approveForSession: "Libera este e os iguais até o bot terminar esta sessão.",
      reply: "Manda o que você escolheu ou escreveu.",
      deny: "O bot não faz, e segue sem isso.",
      denyWithNote: "O bot não faz, e lê o seu recado.",
      cancelTask: "O bot para a tarefa inteira.",
      dismiss: "O bot segue sem a sua resposta.",
    },
    approve: { approveOnce: "Aprovar", approveForSession: "Aprovar nesta sessão", reply: "Enviar resposta" },
    refuse: { deny: "Negar", denyWithNote: "Negar com um recado", cancelTask: "Cancelar a tarefa", dismiss: "Dispensar a pergunta" },
    note: (name: string) => `Recado para ${name}`,
    sendNote: "Negar e enviar o recado",
    noNote: "Voltar às respostas",
    sending: "Enviando sua resposta…",
    accepted: "Respondido",
    /** On a request that arrived while the conversation was open. */
    open: "Abrir",
    notAnswered: (reason: string) => `Sua resposta não foi aceita. ${reason}`,
    many: "Escolha uma ou mais",
    one: "Escolha uma",
    optional: "Pode ficar sem resposta",
    clear: "Limpar a escolha",
    recommended: "Recomendada pelo bot",
    answers: "Respostas",
    ownWords: "Outra resposta…",
    /** Points the conversation's field at this letter. */
    inWords: "Responder com suas palavras",
    ownWordsLabel: (question: string) => `Outra resposta para: ${question}`,
    mustAnswer: "Falta responder esta pergunta.",
  },
  /** What cannot be taken back asks for a second press, in the place of the first. */
  confirm: {
    /** What the control says then. As short as this, it leaves the buttons in the rows they were in. */
    asks: (says: string) => `${says}?`,
    /** Read out with it. */
    again: (does: string) => `Confirma mais uma vez. ${does}`,
    /** Read out when it no longer asks. */
    withdrawn: "Sem a confirmação, nada foi feito.",
    discardDoes: "O texto some e não volta.",
    reloadDoes: "O que você escreveu e não enviou some.",
    awayDoes: "Ele não volta.",
  },
  /** Why a press did nothing, over the top of the conversation. */
  refused: {
    steadying: "A conversa acabou de mudar. Os botões voltam em um segundo.",
    notTaken: "Sua resposta não saiu. Tente de novo em um instante.",
  },
  /** The head of a letter that no longer waits. */
  ended: {
    here: "Respondido",
    elsewhere: "Respondido em outro aparelho",
    outside: "Respondido fora do FoldBots",
    /** What the owner answered, when the words themselves are not known here. */
    answer: {
      approveOnce: "Aprovar",
      approveForSession: "Aprovar nesta sessão",
      reply: null,
      deny: "Negar",
      denyWithNote: "Negar com um recado",
      cancelTask: "Cancelar a tarefa",
      dismiss: "Dispensar a pergunta",
    } satisfies Record<Known<RequestAnswer>, string | null>,
    expired: "O prazo do pedido acabou",
    withdrawn: "O bot retirou o pedido",
    taskCancelled: "A tarefa foi cancelada",
    unknown: "O pedido terminou de um jeito que esta versão não conhece",
    missed: "O pedido terminou enquanto você estava sem conexão",
  },
  /** A bot that stopped and asks nothing. */
  stopped: {
    title: "A tarefa parou antes do fim",
    next: "Escreva abaixo o que fazer agora.",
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
    nameTaken: "Esse nome já está em uso. Escolha outro.",
    folderRefused: "Essa pasta não serve para um bot. Escolha outra.",
    computerUnreachable: "O computador não respondeu.",
    computerFull: "O computador não aguenta mais um bot agora.",
    botWorking: "O bot está trabalhando. Espere ele parar.",
    loginMayNotPublish: "Um bot que usa o seu login não pode publicar sozinho.",
    madeInFile: "Esse bot foi escrito num arquivo do computador e só muda lá.",
    tooMany: "Você chegou ao limite.",
    waitingFull: "Já há mensagens demais esperando esse bot.",
    noticesFull: "Há avisos demais deste bot esperando. Dispense alguns em outro aparelho.",
    spaceNotEmpty: "Só depois de remover os bots e os canais.",
    undecodable: "O serviço não conseguiu ler o que foi enviado.",
    unknownReply: "O serviço respondeu algo que esta versão não conhece.",
  } satisfies Record<Known<CommandRejection> | "undecodable" | "unknownReply", string>,
  /** A reason this build does not know. */
  unknownRefusal: "O serviço recusou por um motivo que esta versão não conhece.",
  bot: {
    details: (name: string) => `Sobre ${name}`,
    unnamed: "Bot sem nome",
    waiting: "Espera sua resposta",
    request: "Este pedido",
    answers: "O que cada resposta faz",
    channels: "Nos canais",
  },
};

export type Catalog = typeof ptBR;
