import type { AwayKind, BotActivity, CommandRejection, EntryRefusal, FailureReason, RequestAnswer, RequestKind } from "@foldbots/client-contract";

const plural = (n: number, one: string, other: string) => (n === 1 ? one : other);
const count = (n: number, one: string, other: string) => `${n} ${plural(n, one, other)}`;

/** The values of an open enum that this build knows. A new one does not compile until it has its words. */
type Known<T> = Extract<T, string>;

/** The link of the first device comes from the computer. */
const NONE_IN = "Se nenhum entrou ainda, use o comando no computador.";

/**
 * Every string the web app shows. Another language is another object of this type. A name passed
 * into a visible sentence arrives isolated (`isolate` in ui/text.tsx); one passed into a label
 * read aloud arrives as is.
 */
export const ptBR = {
  locale: "pt-BR",
  app: {
    connecting: "Conectando ao FoldBots…",
    reconnecting: "Sem conexão. Tentando de novo…",
    tooManyConnections: "O serviço já tem todas as conexões que aceita. Feche outra aba do FoldBots. Tentando de novo…",
    /** Before the owner tries: what stopped, what to do, and that it takes no message. */
    spaceFull:
      "O espaço está cheio. Nem as suas mensagens nem as dos bots entram até haver lugar. Para abrir lugar, aumente o limite de armazenamento na configuração do serviço e inicie o serviço de novo. Você ainda pode ler e responder aos pedidos.",
    outdated: "Esta versão do FoldBots ficou antiga para o serviço. Recarregue a página para usar a nova.",
    reload: "Recarregar",
    noAddress: "Esta instalação não diz onde está o serviço do FoldBots.",
  },
  /** What the page says of this device instead of the space: the head of the card, its sentence, what comes under it, and before the way to a new link. */
  entry: {
    app: "FoldBots",
    naming: {
      head: "Link para entrar",
      says: "Que nome este aparelho vai ter?",
      hint: "Com ele, você reconhece este aparelho na lista.",
      field: "Nome deste aparelho",
      missing: "Escreva um nome para continuar.",
      enter: "Entrar",
      entering: "Entrando",
    },
    paired: (name: string) => `Pronto. Este aparelho entrou como ${name}.`,
    alreadyIn: { head: "Tudo certo", says: "Este aparelho já estava dentro.", goOn: "Abrir o FoldBots" },
    noContact: {
      head: "Sem contato",
      trying: "Tentando",
      says: "O computador do FoldBots não respondeu.",
      hint: "Veja se ele está ligado e se o Tailscale está ativo neste aparelho.",
      tryNow: "Tentar agora",
    },
    refused: {
      notPaired: {
        head: "Primeira vez aqui",
        says: "Este aparelho ainda não entrou.",
        hint: "Para entrar, ele precisa de um link feito em um aparelho que já está dentro.",
        way: "No outro aparelho, abra o FoldBots e toque em",
      },
      /** What the page itself sees is not a whole code. */
      linkCut: {
        head: "Link incompleto",
        says: "Este link não está inteiro.",
        hint: "Copie o link de novo, do começo ao fim, e abra aqui.",
        way: "Se não der, faça outro em um aparelho que já entrou.",
        otherwise: NONE_IN,
      },
      /** The service no longer knows it: it forgets the links when it stops. */
      linkUnknown: { head: "Link encerrado", says: "Este link não vale mais.", hint: "Cada link vale por 5 minutos.", way: "Faça outro em um aparelho que já entrou.", otherwise: NONE_IN },
      linkUsed: {
        head: "Link já usado",
        says: "Outro aparelho já entrou com este link.",
        hint: "Cada link serve para um aparelho só. Se não foi você, abra Aparelhos e remova o que não reconhecer.",
        way: "Para este entrar, faça outro link em um aparelho que já entrou.",
        otherwise: "Se nenhum dos seus entrou ainda, use o comando no computador.",
      },
      /** Its time ran out, or it was cancelled or replaced: the service does not say which. */
      linkExpired: { head: "Link encerrado", says: "Este link não vale mais.", hint: "Cada link vale por 5 minutos.", way: "Faça outro em um aparelho que já entrou.", otherwise: NONE_IN },
      tooManyDevices: {
        head: "Sem lugar",
        says: "Já são 32 aparelhos, o máximo.",
        hint: "Em um aparelho que já entrou, abra Aparelhos e remova um que você não usa mais. Depois tente aqui.",
        way: null,
      },
      tooManyAttempts: { head: "Um minuto de pausa", says: "Foram muitas tentativas seguidas.", hint: "Espere o minuto acabar e tente de novo com o mesmo link.", way: null },
      invalid: {
        head: "Não deu para entrar",
        says: "O serviço não entendeu o pedido deste aparelho.",
        hint: "Recarregue a página e abra um link novo.",
        way: "Faça outro em um aparelho que já entrou.",
        otherwise: NONE_IN,
      },
      /** While another device was in. `removed` has the other cases. */
      deviceRemoved: {
        head: "Aparelho removido",
        says: "Este aparelho foi removido.",
        hint: "As conversas saíram daqui e continuam nos outros aparelhos.",
        way: "Para voltar, faça um link em um aparelho que já entrou",
      },
      deviceExpired: {
        head: "Muito tempo sem uso",
        says: "Este aparelho ficou 90 dias parado.",
        hint: "Por segurança, ele precisa entrar de novo.",
        way: "Se outro aparelho ainda está dentro, faça um link nele",
      },
      notKept: {
        head: "Não deu para entrar",
        says: "Este navegador não guardou o que identifica este aparelho.",
        hint: "Sem isso ele não entra. Se a janela é anônima, use uma comum. Se não é, permita que este endereço guarde dados. Depois recarregue a página, ou abra de novo o link.",
        way: null,
      },
    } satisfies Record<Known<EntryRefusal> | "notKept" | "linkCut", { head: string; says: string; hint: string; way: string | null; /** Under the steps of `way`: with no device in, there is another. */ otherwise?: string }>,
    /** Of a removed device: where the conversations are, and the way back when no other device was in, or when that is not known. */
    removed: {
      hint: "As conversas continuam guardadas no computador do FoldBots.",
      alone: "Para voltar, rode este comando no computador onde o FoldBots está instalado.",
      perhaps: "Se outro aparelho ainda está dentro, faça um link nele",
    },
    /** After one of these, when the page held something. */
    lostText: "A mensagem que você ainda não tinha enviado se perdeu.",
    tryAgain: "Tentar de novo",
    /** `left`: "0:42". */
    tryAgainIn: (left: string) => `Tentar de novo em ${left}`,
    command: {
      nobodyIn: "Nenhum aparelho entrou ainda?",
      nobodyNear: "Nenhum aparelho por perto?",
      hint: "No computador onde o FoldBots está instalado, rode este comando. Ele mostra um link e um código para este aparelho.",
      /** Where `docs/install.md` puts the program: no shell finds it by its name alone. */
      line: "~/.foldbots/foldbots-central pair",
      copied: "Comando copiado",
    },
  },
  /** A press on what had only just come, or moved, did nothing. */
  early: "A tela acabou de mudar. Os botões voltam em um segundo.",
  settings: {
    title: "Ajustes",
    devices: "Aparelhos",
    /** What the row of the devices says under its name. */
    canOpen: (n: number) => `${n} ${plural(n, "pode", "podem")} abrir o FoldBots`,
    look: "Aparência",
    light: "Claro",
    choose: "Escolha um ajuste na lista.",
  },
  /** Names arrive isolated. */
  devices: {
    title: "Aparelhos",
    unnamed: "Aparelho sem nome",
    onlyThis: "Só este pode abrir o FoldBots",
    addAnother: "Adicione outro para usar o FoldBots nele também.",
    order: "Ordem dos aparelhos",
    byUse: "Usados há pouco",
    byAuthor: "Quem deixou entrar",
    list: "Aparelhos que podem abrir o FoldBots",
    others: "Os outros",
    thisOne: "Este aparelho",
    fresh: "Novo",
    leaving: "Vai sair",
    inUse: "em\u00a0uso\u00a0agora",
    seen: (when: string) => `visto ${when.replace(", ", " ")}`.replaceAll(" ", "\u00a0"),
    /** `when`: "em 5 nov" or "hoje, 10:26". */
    cameIn: (when: string) => `Entrou ${when}`,
    by: (author: string, day: string) => `Por ${author}, ${day}`,
    /** Read aloud after `cameIn`, where a line on screen says it. */
    alsoBy: (author: string) => `, por ${author}`,
    /** In place of `by`, when its author was removed. */
    byRemoved: (day: string) => `Entrou por um aparelho removido, ${day}`,
    author: "Quem deixou entrar",
    noAuthor: "Nenhum dos atuais",
    removedAuthor: "Um aparelho removido",
    letIn: "Deixou entrar",
    added: "Entrou",
    lastSeen: "Visto por último",
    effect: {
      thisOne: "Você sai do FoldBots neste aparelho, na hora. Para voltar, ele vai precisar de um link novo.",
      lastOne: "É o único aparelho dentro. Se ele sair, a volta é só com o comando no computador.",
      other: "O acesso acaba na hora.",
      leaves: (n: number, first: string) =>
        n === 1 ? `${first} entrou por ele e continua dentro. Em seguida, você decide se fica.` : `Os ${n} que entraram por ele continuam dentro. Em seguida, você decide um por um.`,
      andThisOne: "Este aparelho também continua.",
      onlyThisOne: "Este aparelho entrou por ele e continua dentro.",
    },
    remove: "Remover",
    confirm: "Confirmar: remover",
    tryAgain: "Tentar de novo: remover",
    /** After one of these three, on the device in the owner's hand. */
    thisToo: "este aparelho",
    confirmShort: "Confirmar",
    cancel: "Cancelar",
    removing: "Removendo",
    /** Read aloud after the first press. */
    again: "Toque de novo no mesmo botão para confirmar.",
    nothingRemoved: (why: string) => `Nada foi removido. ${why}`,
    noAnswer: "O computador do FoldBots não respondeu.",
    left: (name: string) => `${name} saiu.`,
    leftWithNobody: (name: string) => `${name} saiu. Ninguém mais entrou por quem você removeu.`,
    after: {
      head: (n: number, first: string) => (n === 1 ? `${first} saiu` : `${n} aparelhos saíram`),
      /** `author`: the one that left, or null when they are more. */
      cameBy: (n: number, author: string | null) => `${count(n, "aparelho entrou", "aparelhos entraram")} por ${author ?? "quem você removeu"}.`,
      hint: (n: number) => plural(n, "Ele continua dentro. Remova se você não reconhecer.", "Eles continuam dentro. Remova os que você não reconhecer."),
      keep: (n: number) => (n === 1 ? "Manter" : `Manter os ${n}`),
    },
    add: "Adicionar aparelho",
    /** Before the time left, in a box of its own. */
    seeLink: "Ver o link aberto,",
    back: "Voltar aos ajustes",
  },
  /** The link for another device. */
  link: {
    title: "Adicionar aparelho",
    back: "Voltar aos aparelhos",
    head: "Link para um aparelho",
    /** Before the time left, in a box of its own. */
    lasts: "Vale por",
    lastMinute: "Falta um minuto para o link vencer.",
    making: "Fazendo o link",
    point: "Aponte a câmera do outro aparelho para o código.",
    code: "Código com o link para o outro aparelho",
    then: "Ela abre um link. Nele, dê um nome ao aparelho e toque em Entrar.",
    network: "O outro aparelho precisa estar com o Tailscale ativo.",
    /** The service has no address that another device reaches. */
    hereOnly: { says: "Este endereço só abre neste computador.", hint: "Para outro aparelho entrar, o FoldBots precisa de um endereço na sua rede." },
    or: "Ou abra o link no outro aparelho",
    /** The link is too long for a code. */
    noCode: "Abra o link no outro aparelho.",
    once: "Serve para um aparelho só. Quem abrir entra, então não mande para outra pessoa.",
    copied: "Link copiado. Abra no outro aparelho.",
    end: "Cancelar o link",
    ended: "Link cancelado",
    notEnded: (why: string) => `O link não foi cancelado. ${why}`,
    another: "Fazer outro link",
    leave: "Deixar como está",
    seeDevices: "Ver os aparelhos",
    tryAgain: "Tentar de novo",
    used: {
      head: "Link usado",
      now: "agora",
      says: (name: string) => `${name} entrou.`,
      saysAgain: (name: string) => `${name} entrou de novo.`,
      someone: "O outro aparelho",
      hint: "Já pode abrir o FoldBots e ver as conversas.",
    },
    expired: {
      head: "Link vencido",
      says: "O link venceu.",
      nobody: "Ninguém entrou com ele. Faça outro quando estiver com o aparelho na mão.",
      /** The service did not say yet whether someone did. */
      hint: "Faça outro quando estiver com o aparelho na mão.",
    },
    replaced: {
      head: "Link trocado",
      says: "Este link não vale mais.",
      hint: "Um link mais novo foi feito em outro lugar, e só um vale por vez. Se você fizer outro aqui, o de lá para de valer.",
    },
    over: { head: "Link encerrado", says: "Este link não vale mais.", hint: "Se um aparelho entrou com ele, está na lista." },
    full: { head: "Sem lugar", says: "Já são 32 aparelhos, o máximo.", hint: "Remova um que você não usa mais para dar lugar a outro." },
    failed: { head: "Sem contato", says: "Não deu para fazer o link.", hint: "O computador do FoldBots não respondeu. Veja se ele está ligado.", refused: "Link não feito" },
  },
  /** A device that came in, until the owner says that they know it. */
  newcomer: {
    label: "Aparelho novo",
    says: (name: string) => `${name} entrou`,
    oneOf: (n: number) => `1 de ${n}.`,
    /** `when`: "Às 10:26". */
    by: (when: string, author: string) => `${when}, por ${author}`,
    mine: "Fui eu",
    notMine: "Não fui eu",
  },
  copy: { copy: "Copiar", copied: "Copiado", failed: "Não deu para copiar. Selecione o texto e copie." },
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
    todayWord: "hoje",
    onDay: (day: string) => `em\u00a0${day}`,
    onDate: (date: string) => `Em ${date}`,
    atClock: (time: string) => `Às ${time}`,
    hour: (hour: string) => `${Number(hour)}h`,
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
    settings: "Ajustes",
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
