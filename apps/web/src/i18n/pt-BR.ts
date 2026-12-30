import type { AwayKind, BotActivity, CommandRejection, EntryRefusal, FailureReason, FileMissing, FolderProblem, RequestAnswer, RequestKind } from "@foldbots/client-contract";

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
  /** Updating FoldBots. A date is "23 de dezembro", and a device's name arrives isolated. */
  update: {
    title: "Atualização",
    version: (date: string) => `Versão de ${date}`,
    /** The row of it in the settings, under its name and at its end. */
    row: { preparing: "Preparando a versão nova", leaving: "Cancelando", changing: "Trocando de versão", underWay: "Atualizando", fresh: "Nova" },
    looking: { head: "Procurando", says: "Procurando uma versão nova…" },
    current: { head: "Em dia", says: "Você já tem a versão mais nova.", hint: (date: string) => `Ela é de ${date}. O FoldBots só procura outra quando você abre esta página.` },
    neverLooked: { head: "Versão em uso", says: "Falta procurar uma versão nova.", hint: "O FoldBots procura quando você abre esta página." },
    noAnswer: {
      head: "Sem resposta",
      says: "Não deu para procurar.",
      hint: "O computador não conseguiu falar com o lugar de onde vêm as versões. Veja se ele está com internet. Nada mudou.",
      /** It is the owner's computer that did not answer. */
      computer: "O computador do FoldBots não respondeu. Veja se ele está ligado. Nada mudou.",
    },
    look: "Procurar",
    lookAgain: "Procurar de novo",
    tryAgain: "Tentar de novo",
    tooSoon: "Procurei há menos de um minuto. Espere um pouco.",
    offer: {
      head: "Versão nova",
      says: (date: string) => `Há uma versão nova, de ${date}.`,
      changes: "O que muda",
      more: (n: number) => `E mais ${count(n, "mudança", "mudanças")}.`,
      internal: "Só correções internas.",
      /** The last look got no answer, and this is what the one before found. */
      old: "Não deu para procurar outra mais nova agora.",
      working: (n: number) => `${n} ${plural(n, "bot está", "bots estão")} trabalhando agora.`,
      waiting: (n: number) => `${n} ${plural(n, "bot espera", "bots esperam")} sua resposta agora.`,
      both: (working: number, waiting: number) => `${working} ${plural(working, "bot está", "bots estão")} trabalhando agora, e ${waiting} ${plural(waiting, "espera", "esperam")} sua resposta.`,
      nobody: "Nenhum bot está trabalhando agora.",
      // The engine may take up a turn that the change cut, by how it is set. It never does an approval that was open, nor a turn
      // that had not begun. So that a bot goes on is no more than possible.
      stops: "O bot que estiver trabalhando na hora da troca para no meio. Talvez ele continue quando o FoldBots voltar. Se não continuar, peça de novo.",
      stopsWaiting: "O bot que estiver trabalhando ou esperando sua resposta na hora da troca para no meio. Talvez ele continue quando o FoldBots voltar. Se não continuar, peça de novo.",
      then: "Preparar leva alguns minutos, e tudo continua funcionando. No fim, o FoldBots para por mais alguns minutos e volta sozinho. Depois, só dá para voltar à versão de antes pelo computador.",
      start: "Atualizar",
      confirm: "Confirmar: atualizar",
      cancel: "Cancelar",
      silent: "A atualização não começou. O computador do FoldBots não respondeu.",
      refused: "A atualização não começou. Tente de novo.",
      newer: "Chegou uma versão ainda mais nova. Veja o que muda.",
      gone: "Esta versão não está mais disponível.",
    },
    going: {
      head: "Atualizando",
      step: (n: number) => `Passo ${n} de 3`,
      fetching: "Baixando a versão nova.",
      building: "Montando a versão nova.",
      stillWorks: "Tudo continua funcionando, e você pode sair daqui.",
      /** `when`: "às 14:20". `whom`: one of `whom` below, or nothing of this device. */
      began: (when: string, whom: string) => `Começou ${when}${whom}.`,
      leave: "Cancelar a atualização",
      changing: "Trocando de versão.",
      comesBack: "O FoldBots volta sozinho em alguns minutos. Você não precisa fazer nada.",
      /** A part of it that this app does not know. */
      other: "O FoldBots está sendo atualizado.",
    },
    steps: {
      fetch: { says: "Baixar a versão nova", hint: null },
      build: { says: "Montar a versão nova", hint: "É a parte mais demorada." },
      change: { says: "Trocar de versão", hint: "O FoldBots para por alguns minutos e volta sozinho. O bot que estiver trabalhando para no meio." },
      /** Read aloud after each step. */
      done: ", feito",
      now: ", agora",
      later: ", falta",
    },
    leaving: { head: "Cancelando", says: "Cancelando a atualização…", hint: "Tudo continua funcionando." },
    left: { head: "Cancelada", says: "A atualização foi cancelada.", hint: (date: string) => `Nada mudou. Você continua na versão de ${date}.`, see: "Ver a versão nova", at: (when: string, whom: string) => `Cancelada ${when}${whom}.` },
    /** Who began an update, or left it. */
    whom: { computer: ", no computador", device: (name: string) => `, por ${name}` },
    tooLate: "Não deu tempo de cancelar. A troca já tinha começado.",
    notLeft: "Não deu para cancelar. O computador do FoldBots não respondeu.",
    late: {
      says: "Está demorando mais que o normal.",
      hint: "No computador, abra a pasta do FoldBots e rode este comando. Ele diz o que está acontecendo.",
      then: "Se o FoldBots voltar antes, esta página muda sozinha.",
    },
    status: "scripts/first-bot.sh status",
    bring: "scripts/first-bot.sh update",
    commandCopied: "Comando copiado",
    done: { head: "Atualizado", says: (date: string) => `O FoldBots está na versão de ${date}.`, hint: "As conversas continuam onde estavam. Se um bot parou no meio e não continuar sozinho, peça de novo." },
    arrived: (date: string) => `Pronto. O FoldBots está na versão de ${date}.`,
    failed: {
      head: "Não atualizou",
      says: "A atualização não deu certo, e nada mudou.",
      stays: (date: string) => `Você continua na versão de ${date}.`,
      why: {
        noRoom: { says: "Faltou espaço no computador.", then: "Apague nele o que você não usa mais e tente de novo." },
        networkLost: { says: "A internet do computador caiu no meio.", then: "Quando ela voltar, tente de novo." },
        cannotBuild: { says: "A versão nova não pôde ser montada.", then: "Confira a internet do computador e tente de novo. Se falhar outra vez, espere a próxima versão." },
        interrupted: { says: "O computador desligou no meio.", then: "Agora que ele voltou, tente de novo." },
      },
      unknown: { says: "O computador não disse o motivo.", then: "Tente de novo." },
    },
    history: {
      says: "O histórico das versões mudou.",
      hint: "A versão nova não é continuação da que você usa, então nada foi instalado. Se não foi você que mudou, pode ter sido outra pessoa.",
      first: "Veja no computador antes de continuar.",
      run: "Na pasta do FoldBots, rode:",
    },
    threeTimes: {
      says: "Esta versão já falhou 3 vezes.",
      hint: (date: string) => `Nada mudou, e você continua na versão de ${date}. Para tentar outra vez, abra a pasta do FoldBots no computador e rode este comando.`,
      then: "Quando sair outra versão, o botão volta a aparecer aqui.",
    },
    wentBack: { says: (date: string) => `A versão nova não ligou, e o FoldBots voltou para a de ${date}.`, hint: "Nenhuma conversa se perdeu. Se um bot parou no meio e não continuar sozinho, peça de novo." },
    /** It ended in a way that this app does not know. */
    ended: { head: "Terminou", says: "A última atualização terminou.", hint: (date: string) => `O FoldBots está na versão de ${date}.` },
    computer: {
      head: "No computador",
      says: "Esta atualização precisa ser feita no computador.",
      hint: (date: string | null) => `${date === null ? "" : `É a versão de ${date}. `}No computador, abra a pasta do FoldBots e rode este comando.`,
    },
    /** Over whatever is open, while the version changes and after. */
    band: {
      label: "Situação do FoldBots",
      changing: { says: "Trocando de versão", hint: "O FoldBots volta sozinho em alguns minutos." },
      late: { says: "Está demorando mais que o normal", hint: "No computador, abra a pasta do FoldBots e rode:" },
      back: { says: "O FoldBots foi atualizado", hint: "Envie ou copie o que você escreveu, e recarregue a página.", loses: "O texto que você escreveu vai se perder." },
      copy: "Copiar o texto",
      copied: "Texto copiado.",
      reload: "Recarregar",
      confirm: "Confirmar: recarregar",
    },
    cannotSend: "Ainda não dá para enviar. O texto continua aqui.",
    cannotAnswer: "Ainda não dá para responder. O FoldBots volta em alguns minutos.",
    /** The strip over the list. */
    notice: {
      label: "Atualização",
      began: (device: string) => `${device} começou uma atualização`,
      mine: "Entendi",
      failed: { says: "A atualização não deu certo", hint: "Nada mudou." },
      wentBack: { says: "A versão nova não ligou", hint: (date: string) => `O FoldBots voltou para a de ${date}.` },
      why: "Ver o motivo",
    },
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
    dayAt: (day: string, time: string) => `${day} às ${time}`,
    hour: (hour: string) => `${Number(hour)}h`,
    byClock: (time: string) => `às ${time}`,
    dayOfMonth: (day: number, month: string, year: number | null) => `${day} de ${month}${year === null ? "" : ` de ${year}`}`,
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
    favorites: "Favoritos",
    actions: "Ações",
    newRequest: "Novo pedido",
    waiting: (n: number) => `${n} ${plural(n, "precisa", "precisam")} de você`,
    notYet: (place: string) => `${place}: ainda não existe nesta versão.`,
  },
  /** The plus button, and what it opens. */
  create: {
    label: "Criar",
    open: "Novo pedido, bot ou canal",
    close: "Fechar",
    request: { name: "Novo pedido", says: "Para um bot ou um canal" },
    bot: { name: "Novo bot", says: "Um nome e uma função bastam" },
    channel: { name: "Novo canal", says: "Uma conversa com vários bots" },
  },
  /** A bot the owner makes. A `name` arrives isolated, and is absent while there is none or it is too long for a sentence. */
  newBot: {
    title: "Novo bot",
    firstTitle: "Seu primeiro bot",
    back: "Voltar",
    making: "Criando",
    kept: "O que você preencheu ficou guardado.",
    resumed: "Continuando de onde você parou.",
    dropped: "Pronto, do começo.",
    othersAreTold: "Seus outros aparelhos vão mostrar um aviso sobre esta pasta.",
    ideas: "Ideias",
    /** The home of who never had a bot. */
    first: {
      head: "Primeiro bot",
      says: "Este vai ser o seu primeiro bot.",
      what: "Um bot trabalha no seu computador enquanto você faz outra coisa. Você pede por aqui, e a resposta chega aqui.",
      start: "Escolher o rosto",
      noneYet: "Nenhum bot ainda.",
      waits: (name: string | null) => `${name ?? "Seu primeiro bot"} está esperando você.`,
      missing: (things: string, n: number) => `${plural(n, "Falta", "Faltam")} ${things}. O que você respondeu está guardado.`,
      onlyToCheck: "Só falta conferir e criar.",
      goOn: "Continuar",
      again: "Começar de novo",
    },
    /** The home with no bot yet, while one is being made. */
    onItsWay: { head: "Criando o bot", says: (name: string | null) => `${name ?? "O bot"} está sendo criado.`, what: "Isso pode levar um momento. Quando terminar, o bot aparece aqui.", follow: "Acompanhar" },
    /** The home of an owner who had a bot, and has none now. */
    emptySpace: { head: "Novo bot", says: "Este espaço está vazio.", what: "Um nome e uma função bastam.", start: "Criar um bot" },
    /** Each question of the first bot, and what stands under it. */
    look: {
      asks: "Que rosto o bot vai ter?",
      hint: "É por ele que você acha o bot nas listas. Mude o que quiser, ou siga assim.",
      asksAgain: (name: string | null) => `Este é o rosto ${name === null ? "do bot" : `de ${name}`}.`,
      hintAgain: "Mude o que quiser, ou siga assim.",
      draw: "Sortear",
      more: "Olhos e temperamento",
      change: "Mudar o rosto",
    },
    name: { asks: "Que nome o bot vai ter?", hint: "É assim que você vai chamar por ele nas conversas.", ideas: ["Nuno", "Mel", "Zeca", "Lina"], other: "Outro nome", example: "Ex.: Lina", label: "Nome" },
    job: {
      asks: (name: string | null) => `O que ${name ?? "este bot"} vai fazer?`,
      hint: "Escolha uma ideia, ou escreva a sua em uma ou duas palavras.",
      other: "Outra coisa",
      example: "Ex.: Integrações",
      label: "Função",
      /** `does` goes to the service as what the bot is for, in the words the owner saw. `requests` are the first ones to make. */
      ideas: [
        { name: "Textos", does: "Escreve, revisa e resume.", requests: ["Escreva um convite para um almoço", "Faça um modelo de carta", "Resuma um texto que eu vou colar"] },
        { name: "Contas", does: "Soma gastos, monta planilhas e organiza recibos.", requests: ["Monte uma planilha de gastos do mês", "Faça um modelo de recibo", "Some os valores que eu vou mandar"] },
        { name: "Site", does: "Cria páginas e cuida delas.", requests: ["Crie uma página com o meu contato", "Faça uma página de convite", "Diga o que um site precisa ter"] },
        { name: "Agenda", does: "Organiza datas, prazos e listas.", requests: ["Monte uma lista para a semana", "Planeje uma festa para 20 pessoas", "Faça uma lista de compras"] },
        { name: "Fotos", does: "Separa, renomeia e organiza imagens.", requests: ["Crie uma pasta para cada mês", "Diga como organizar minhas fotos", "Sugira nomes para os arquivos"] },
        { name: "Pesquisa", does: "Procura, compara e resume.", requests: ["Compare três jeitos de guardar fotos", "Resuma uma página que eu vou mandar", "Monte um roteiro de três dias"] },
      ],
    },
    folder: {
      asks: (name: string | null) => `Onde ${name ?? "o bot"} vai trabalhar?`,
      hint: "Cada bot tem uma pasta no seu computador. O trabalho fica guardado nela.",
      fresh: "Em uma pasta nova",
      existing: "Em uma que já existe",
      existingHint: "Melhor se os arquivos já estão no computador.",
      choose: "Escolher a pasta",
      label: "Pasta",
      chosen: (path: string) => `Pasta: ${path}`,
      notNamed: "Uma pasta nova",
      useFresh: "Usar uma pasta nova",
      touches: "O bot vai mexer direto nos arquivos desta pasta.",
      noWayBack: "O que ele mudar ou apagar não volta sozinho. Guarde uma cópia.",
      git: "Esta pasta é um projeto com git. Antes de usar o git nela, veja o que o bot mudou.",
    },
    rest: {
      asks: (name: string | null) => `${name ?? "O bot"} já pode começar.`,
      hint: "Isto já vem escolhido. Mude agora, ou depois, no lápis da conversa.",
      make: (name: string | null) => `Criar ${name ?? "o bot"}`,
    },
    goOn: "Continuar",
    make: "Criar bot",
    again: "Tentar de novo",
    answered: "O que você já respondeu",
    change: "Mudar",
    then: (things: string) => `Depois: ${things}.`,
    thenOnlyCheck: "Depois é só conferir e criar.",
    /** Inside a sentence, as what is still to come or missing. */
    things: { look: "o rosto", name: "o nome", job: "a função", folder: "a pasta" },
    parts: { look: "Rosto", name: "Nome", job: "Função", folder: "Pasta" },
    missing: (things: string, n: number) => `${plural(n, "Falta", "Faltam")} ${things}.`,
    list: (things: readonly string[]) => (things.length < 2 ? things.join("") : `${things.slice(0, -1).join(", ")} e ${things.at(-1) ?? ""}`),
    counted: (n: number, max: number) => `${n} de ${max}`,
    wrong: {
      name: { first: "Escolha uma ideia ou escreva um nome.", quick: "Escreva um nome." },
      job: { first: "Escolha uma ideia ou escreva a sua.", quick: "Escreva a função em uma ou duas palavras." },
      folder: "Escolha a pasta do bot.",
      taken: {
        bot: (name: string) => `Já existe um bot chamado ${name}. Escolha outro nome.`,
        channel: (name: string) => `Já existe um canal chamado ${name}. Escolha outro nome.`,
        space: (name: string) => `Já existe um espaço chamado ${name}. Escolha outro nome.`,
      },
    },
    /** The service made no bot. `why`: what stopped it. */
    failed: {
      noContact: { first: "O computador não respondeu.", quick: "O computador do FoldBots não respondeu." },
      noRoom: "Não há lugar para mais um bot.",
      notOffered: "Este serviço não cria mais um bot assim.",
      noSpace: "O espaço deste bot não existe mais.",
      /** Where no other folder can be chosen: the new one has the name of what the bot does. */
      onlyFolder: "Um bot não pode começar nesta pasta agora. Com outra função, a pasta é outra.",
      kept: { first: "O bot não foi criado, e suas respostas continuam aqui.", quick: "O bot não foi criado. O que você preencheu continua aqui." },
      keptToo: "O bot não foi criado, e o que você preencheu continua aqui.",
      isItOn: { first: "Veja se o computador está ligado.", quick: "Veja se o computador está ligado e tente de novo." },
      /** It and the next only where a bot can be removed. */
      full: "Feche programas no computador ou remova um bot que você não usa. Depois, tente de novo.",
      noRoomDo: "Remova um que você não usa mais para dar lugar a outro.",
    },
    limit: {
      head: "Sem lugar",
      bots: { says: "Já são 50 bots, o máximo.", what: "Contam os de todos os espaços.", remove: "Remova um que você não usa mais para dar lugar a outro. A conversa fica, só para leitura.", go: "Ver os bots" },
      conversations: { says: "Bots e canais já somam 100, o máximo.", what: "Contam os de todos os espaços.", remove: "Remova um bot ou apague um canal que você não usa mais.", go: "Ver o início" },
    },
    /** Its conversation, with nothing in it yet. */
    arrived: {
      says: (name: string) => `${name} chegou.`,
      hint: "Peça uma coisa pequena, para ver como funciona.",
      ideas: "Ideias de primeiro pedido",
      requests: ["Diga como você pode me ajudar", "Faça uma lista do que você precisa", "Sugira por onde começar"],
      whatIsThere: "Conte o que há nesta pasta",
      /** Its folder and a full stop come after it, and then `askFirst`. */
      worksIn: (name: string) => `${name} trabalha em`,
      askFirst: "Peça a primeira coisa.",
      canLeave: "Pode sair daqui. O trabalho continua no computador, e a resposta chega nesta conversa.",
    },
  },
  face: {
    title: "Rosto",
    done: "Pronto",
    parts: "Partes do rosto",
    /** The parts, as their tabs say them. */
    tabs: ["Forma", "Cor", "Olhos", "Boca", "Detalhe", "Jeito"],
    tempers: { calm: "Mexe pouco", shy: "Desvia o olhar", lively: "Pula mais", curious: "Olha o que você escreve" },
    /** "Menta, curioso". */
    both: (paint: string, temper: string) => `${paint}, ${temper.toLowerCase()}`,
  },
  /** How a bot works. */
  work: {
    title: "Como trabalha",
    /** "Opus 5.6, age direto, pergunta só para enviar". */
    all: (strength: string, acts: string, publishes: string) => `${strength}, ${acts.toLowerCase()}, ${publishes.toLowerCase()}`,
    strength: {
      name: "Modelo",
      choices: {
        strongest: { name: "Opus 5.6", says: "Acerta mais em tarefas longas ou difíceis, e demora mais." },
        fastest: { name: "Sonnet 5.6", says: "Responde antes e gasta menos do seu plano." },
      },
      note: "Usa o Claude Code que já está neste computador, com a sua conta. Não há nada para digitar.",
      phrases: {
        strongest: { name: "Usa o Opus 5.6", says: "Acerta mais em tarefas difíceis, e demora mais." },
        fastest: { name: "Usa o Sonnet 5.6", says: "Responde antes, e gasta menos do seu plano." },
      },
    },
    acts: {
      name: "Como age",
      choices: {
        directly: { name: "Age direto", says: "Muda arquivos e roda comandos na pasta, sem parar para perguntar." },
        asksFirst: { name: "Pergunta antes", says: "Cada arquivo que muda e cada comando esperam o seu sim." },
      },
      locked: "Ainda não dá para escolher: o app ainda não mostra os pedidos deste bot.",
      phrases: {
        directly: { name: "Age direto na pasta", says: "Muda arquivos e roda comandos sem parar para perguntar." },
        asksFirst: { name: "Pergunta antes de agir", says: "Cada mudança na pasta espera o seu sim." },
      },
    },
    publishes: {
      name: "Para publicar",
      choices: {
        asksAlways: { name: "Pergunta sempre", says: "Antes de guardar uma versão no seu projeto e antes de enviar para fora." },
        asksToSend: { name: "Pergunta só para enviar", says: "Guarda versões no seu projeto. Antes de enviar ao repositório que você divide com outras pessoas, pergunta." },
        onItsOwn: {
          name: "Envia o que é dele",
          says: "Envia sozinho para uma parte separada do repositório, só com o trabalho dele (um “branch”). A versão principal não muda.",
        },
      },
      locked: "Não dá para escolher: este bot usa o seu acesso ao Claude e poderia publicá-lo sem você ver.",
      phrases: {
        asksAlways: { name: "Pergunta antes de publicar", says: "Até para guardar uma versão no seu projeto." },
        asksToSend: { name: "Pergunta antes de enviar", says: "Só manda o trabalho para fora com o seu sim." },
        onItsOwn: { name: "Envia o que é dele", says: "Só para uma parte separada do repositório. A versão principal não muda." },
      },
    },
  },
  folders: {
    title: "Escolher a pasta",
    where: "No computador do FoldBots",
    write: "Escreva o caminho ou escolha abaixo",
    example: "Projetos/cartazes",
    home: "Sua pasta pessoal",
    above: "Subir",
    up: (to: string | null) => `Subir para ${to ?? "sua pasta pessoal"}`,
    /** While the list is on its way. */
    reading: "As pastas ficam no computador do FoldBots.",
    openOnly: "Só para abrir",
    holdsBot: "Um bot trabalha aqui dentro",
    worksHere: (bot: string) => `${bot} trabalha aqui`,
    aBotWorksHere: "Um bot trabalha aqui",
    worksHereAlready: (bot: string) => `${bot} já trabalha nesta pasta.`,
    aBotWorksHereAlready: "Um bot já trabalha nesta pasta.",
    inHoldsBot: "Um bot já trabalha aqui dentro. Escolha outra pasta.",
    inOpenOnly: "Um bot não pode trabalhar nesta pasta. Escolha uma dentro dela.",
    make: "Criar uma pasta aqui",
    makeName: "Nome da pasta nova",
    makeIt: "Criar",
    makeWritten: (name: string) => `Criar “${name}”`,
    named: {
      empty: "Escreva o nome da pasta.",
      hidden: "O nome não pode começar com ponto.",
      exists: "Já existe uma pasta com esse nome.",
      impossible: "Uma pasta não pode ter esse nome.",
    },
    isNew: "Esta pasta ainda não existe. Ela será criada junto com o bot.",
    noneInside: "Não há outras pastas aqui dentro.",
    notShown: "Não aparecem: pastas ocultas, de programas e as que outras pessoas podem mudar.",
    use: (name: string) => `Usar “${name}”`,
    /** At the foot, while the open folder cannot be used. */
    then: {
      start: "Abra uma pasta para começar.",
      open: "Abra a pasta em que o bot vai trabalhar.",
      another: "Abra outra pasta.",
      makeOrOpen: "Crie esta pasta ou abra outra.",
      above: "Abra uma das pastas acima.",
    },
    noContact: { head: "Sem contato", says: "O computador não respondeu.", what: "As pastas ficam nele. Veja se está ligado e tente de novo. O que você já preencheu continua guardado.", again: "Tentar de novo" },
    wrong: {
      missing: "Esta pasta não existe no computador.",
      exists: "Já existe uma pasta com esse nome.",
      topFolder: "Escolha uma pasta dentro desta.",
      takenByBot: "Um bot já trabalha nesta pasta. Escolha outra.",
      notAllowed: "Um bot não pode trabalhar nesta pasta. Escolha outra.",
      othersCanWrite: "Outras pessoas deste computador podem mudar esta pasta. Escolha outra.",
      cannotWork: "Um bot não pode começar nesta pasta agora. Escolha outra.",
    } satisfies Record<Known<FolderProblem>, string>,
    takenBy: (bot: string) => `${bot} já trabalha nesta pasta. Escolha outra.`,
  },
  /** A device put a bot in a folder that already existed. */
  folderNotice: {
    label: "Bot em uma pasta sua",
    works: (bot: string, folder: string) => `${bot} trabalha na sua pasta ${folder}`,
    worked: (bot: string, folder: string) => `${bot} trabalhou na sua pasta ${folder}`,
    several: (n: number) => `${n} bots trabalham em pastas suas`,
    gone: "Já foi removido.",
    /** This device put the same bot in a folder before, and cannot dismiss what waits behind that. */
    onAnother: "Só outro aparelho seu pode dispensar este aviso.",
    /** Those of the same bots that wait behind the ones shown. */
    waiting: (n: number) => `Mais ${n} ${plural(n, "pasta", "pastas")}`,
    /** `by`: "Às 14:20, por Telefone azul". */
    waits: (bot: string, folder: string, by: string) => `${bot} na pasta ${folder}. ${by}.`,
    reading: "Lendo os avisos",
    page: {
      back: "Voltar",
      head: "Não foi você",
      works: (bot: string, folder: string) => `${bot} trabalha direto na sua pasta ${folder}.`,
      worked: (bot: string, folder: string) => `${bot} trabalhou direto na sua pasta ${folder}.`,
      several: (n: number) => `${n} bots trabalham direto em pastas suas.`,
      /** `when`: "hoje às 14:20". */
      by: (device: string, when: string) => `Isso foi feito no aparelho ${device}, ${when}. Se ele não está com você, faça isto agora:`,
      removeDevice: "Remover o aparelho",
      stopsAtOnce: (device: string) => `${device} para de entrar na hora.`,
      deviceLeft: (device: string) => `${device} já saiu`,
      cannotEnter: "Ele não entra mais no FoldBots.",
      botLeft: (bot: string) => `${bot} já saiu`,
      stayed: "A pasta e a conversa ficaram.",
      read: "Ler o que foi pedido",
      readOf: (bot: string) => `Ler a conversa de ${bot}`,
      inTalk: (bot: string) => `Na conversa de ${bot}.`,
      look: "Olhe o que mudou na pasta antes de abrir ou rodar algo dela. O FoldBots não traz arquivos de volta: só uma cópia sua traz.",
      stolen: "Se o aparelho foi roubado, saia da sua conta do Claude em todos os lugares e entre de novo.",
      solved: "Já resolvi, tirar o aviso",
      dismissed: "Aviso dispensado em todos os aparelhos.",
      refused: "O serviço não dispensou o aviso. Ele continua aqui.",
      noContact: "Sem conexão com o FoldBots. O aviso continua aqui.",
    },
  },
  home: {
    waiting: "Precisam de você",
    /** The line of a bot nobody has written to. */
    ready: "Pronto para o primeiro pedido.",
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
    label: "Tema",
    /** What the row in the settings says while the theme is the device's. */
    asDevice: "Segue o aparelho",
    follow: "Seguir o aparelho",
    followSays: "Fica claro ou escuro junto com ele.",
    night: "Quando ele estiver escuro, usar",
    dark: "Escuro",
    blue: "Azul",
    light: "Claro",
    onlyHere: "Vale só neste aparelho.",
  },
  /** Beside the list, with no conversation open. `names` arrive isolated. */
  empty: {
    label: "Nenhuma conversa aberta",
    waiting: (names: string, n: number) => (n > 2 ? `${n} bots precisam de você.` : `${names} ${plural(n, "precisa", "precisam")} de você.`),
    chooseWaiting: (n: number) => plural(n, "Abra a conversa para ver o pedido.", "Escolha um deles para abrir a conversa."),
    choose: "Escolha alguém na lista para conversar.",
    working: (names: string, n: number) => `${names} ${plural(n, "está", "estão")} trabalhando.`,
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
    toEnd: "Ir para o fim da conversa",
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
    /** Why, of a message: its text stays in the conversation. */
    noRoom: "O espaço está cheio. O texto continua aqui para você enviar quando houver lugar.",
    retry: "Tentar de novo",
    dismiss: "Descartar",
    writing: "Escrevendo…",
    /** What a screen reader calls the parts of a message that scroll by themselves. */
    code: "Código",
    table: "Tabela",
    /** Over a patch that names no file. */
    patch: "Alterações",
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
    /** What a bot shows. Its words come from the bot, and stand for it wherever it is not seen. */
    picture: {
      add: "Adicionar imagem",
      photos: "Fotos",
      files: "Arquivos",
      cancel: "Cancelar",
      remove: "Remover imagem",
      sent: "Imagem enviada",
      preparing: "Preparando imagem…",
      uploading: "Enviando imagem",
      uploadFailed: "A imagem não foi enviada. Tente enviar de novo.",
      cannotAdd: "Não foi possível abrir a imagem. Escolha outra foto ou arquivo.",
      limit: "Envie até 8 imagens por mensagem.",
      waiting: "Há imagens demais esperando envio. Envie ou remova as de outras conversas.",
      changed: "A mensagem mudou. Confira os destinatários e envie de novo.",
      coming: "A imagem está vindo…",
      open: "Abrir a imagem",
      close: "Fechar a imagem",
      notHad: "A imagem não veio.",
      broken: "Este aparelho não conseguiu abrir a imagem.",
      missing: {
        notFound: "O arquivo da imagem não está no computador, ou não pode ser lido.",
        outside: "O bot só pode mostrar arquivos da pasta dele.",
        notShown: "O arquivo não é uma imagem que dá para mostrar.",
        tooLarge: "A imagem é grande demais para mostrar.",
        noRoom: "Não há mais lugar para guardar imagens.",
        removed: "A imagem foi apagada junto com o bot.",
        unavailable: "O computador não entregou a imagem a tempo.",
      } satisfies Record<Known<FileMissing>, string>,
      /** Also for a reason this build does not know. */
      missingUnknown: "Não dá para mostrar a imagem.",
      /** In brackets after the words of a picture that a message only names. */
      lost: "imagem que não dá para mostrar",
      /** Under a message, in the page of before, which draws none. */
      notHere: (n: number) => `${count(n, "imagem", "imagens")} que esta versão não mostra`,
    },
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
    spaceFull: "O espaço está cheio. Tente de novo quando houver lugar.",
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
    noticesFull: "Há avisos demais esperando. Dispense alguns antes.",
    spaceNotEmpty: "Só depois de remover os bots e os canais.",
    offerGone: "Essa atualização não está mais disponível. Procure de novo.",
    updateOpen: "O FoldBots já está se atualizando.",
    updateChanging: "A troca de versão já começou e não dá mais para cancelar.",
    needsComputer: "Essa atualização só pode ser feita no computador.",
    taskNotFound: "Essa tarefa não existe mais.",
    taskEnded: "Essa tarefa já terminou.",
    routineNotFound: "Essa rotina não existe mais.",
    routineChangedMeanwhile: "Essa rotina mudou em outro aparelho. Veja como ela ficou antes de salvar.",
    routineRunOpen: "Essa rotina já está rodando ou esperando a vez.",
    tooManyRoutines: "Você chegou ao limite de rotinas.",
    unknownZone: "O serviço não conhece esse fuso horário.",
    noDays: "Escolha pelo menos um dia.",
    botNotInChannel: "O bot não está nessa conversa, ou ela não existe mais.",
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
  /** Who the owner talks to, on a page of its own. */
  profile: { close: "Fechar perfil", folder: "Pasta", state: "Estado", favorite: "Favorito", yes: "Sim", no: "Não" },
  /** The page that edits a bot. A `name` arrives isolated. */
  editBot: {
    /** Of the notices of its folder. This device cannot dismiss its own. */
    noticesFull: "Há avisos demais deste bot esperando. Dispense alguns em outro aparelho.",
    title: (bot: string) => `Editar ${bot}`,
    /** The pencil of a conversation. */
    open: (bot: string) => `Editar ${bot}`,
    isWorking: (name: string) => `${name} está trabalhando.`,
    whatWaits: "O que está com cadeado espera o trabalho terminar. O resto muda na hora.",
    /** In a row with a lock, of what the owner chose there before. */
    setAside: "O que você escolheu aqui fica de lado até lá. O resto você já pode salvar.",
    keepAsIs: "Manter como está",
    locked: (name: string) => `${name} está trabalhando. Isto só muda com o trabalho terminado ou em pausa.`,
    pauseNow: "Pausar agora",
    works: "Trabalho",
    thisBot: "Este bot",
    folder: {
      name: "Pasta no computador",
      forgets: (name: string) => `Se você trocar a pasta, ${name} esquece o que vocês conversaram. Os arquivos ficam onde estão.`,
      ownNotice: "Seus outros aparelhos mostram um aviso sobre esta pasta. Só um deles pode dispensá-lo.",
      change: "Trocar a pasta",
      willForget: (name: string) => `${name} vai esquecer o que vocês conversaram.`,
      noWayBack: "Voltar para a pasta antiga não traz a memória de volta.",
      stays: "As conversas continuam no app, para você ler. Os arquivos da pasta antiga ficam onde estão, e nada é copiado para a nova.",
      another: "Escolher outra",
      keep: "Manter a pasta de antes",
      confirm: "Confirmar: trocar a pasta",
      now: "A pasta de agora",
      isNew: "Esta pasta ainda não existe. Ela será criada quando você salvar.",
    },
    save: "Salvar",
    saving: "Salvando",
    discard: "Descartar",
    confirmDiscard: "Confirmar: descartar",
    saved: "Salvo.",
    savedRest: "Salvo. O que está com cadeado continua de lado.",
    startsOver: (name: string) => `Salvo. ${name} começa do zero na pasta nova.`,
    discarded: "Voltou ao que era.",
    notSaved: "As mudanças não foram salvas.",
    failed: "Nada mudou. O que você preencheu continua aqui.",
    isItOn: "Veja se o computador está ligado e tente de novo.",
    /** The answer was lost with the connection, and the computer may still be at it. */
    notKnownYet: "A conexão caiu antes da resposta. Ainda não dá para saber se mudou.",
    neverKnown: "A conexão caiu antes da resposta, e não deu para saber se mudou.",
    checkFirst: "O que você preencheu continua aqui. Confira o bot antes de salvar de novo.",
    /** Of a bot whose page is not on screen. */
    away: {
      notSaved: (name: string, why: string) => `As mudanças de ${name} não foram salvas. ${why}`,
      neverKnown: (name: string) => `Não deu para saber se ${name} mudou. Confira antes de tentar de novo.`,
      notRemoved: (name: string, why: string) => `${name} não saiu. ${why}`,
      /** Another device removed it with changes on the page. */
      left: (name: string) => `${name} saiu do app. As mudanças que você fazia não foram salvas.`,
    },
    pause: { name: "Pausar", says: "Não começa nada até você retomar.", atWork: "Para agora. O que já foi feito fica na pasta." },
    resume: { name: "Retomar", says: "Volta a trabalhar e lê o que você escreveu." },
    paused: (name: string) => `${name} está em pausa.`,
    resumed: (name: string) => `${name} voltou.`,
    nothingChanged: (why: string) => `Nada mudou. ${why}`,
    remove: {
      name: "Remover",
      says: "Sai do app. A pasta fica.",
      goes: "Sai",
      stays: "Fica",
      theBot: "O bot, a memória dele e as rotinas que você deu a ele.",
      /** `channels`: "#a e #b". */
      leavesChannels: (channels: string, n: number) => `Também sai ${plural(n, "do canal", "dos canais")} ${channels}.`,
      endsWork: "O trabalho de agora para.",
      theFolder: "A pasta, com todos os arquivos.",
      theTalk: "A conversa, só para leitura.",
      ask: (name: string) => `Remover ${name}`,
      done: (name: string) => `${name} saiu. A conversa ficou para leitura.`,
      notKnownYet: "A conexão caiu antes da resposta. Ainda não dá para saber se o bot saiu.",
    },
  },
  /** The menu of a bot's row. */
  rowMenu: { open: "Abrir a conversa", edit: "Editar" },
  /** Over the field of a bot that takes no message now. */
  held: {
    paused: "Em pausa. O que você escrever espera.",
    full: "Já são 256 mensagens esperando, o máximo. Retome para enviar mais.",
    fullAndAway: "Já são 256 mensagens esperando, o máximo. O computador não responde. Quando ele voltar, elas seguem.",
    /** Neither the pause nor the computer lets them go by itself. */
    fullPausedAndAway: "Já são 256 mensagens esperando, o máximo. O computador não responde. Elas seguem quando ele voltar e você retomar.",
    fullNoFolder: "Já são 256 mensagens esperando, o máximo. Elas seguem quando a pasta voltar ou você escolher outra.",
    notSent: "A mensagem não foi enviada. O texto continua aqui.",
    /** The app does not know what they wait for. */
    tooMany: "Já há mensagens demais esperando este bot. O texto continua aqui.",
  },
  /** `day`: "hoje", "em 5 nov". */
  removedBot: {
    sign: "Removido",
    on: (day: string) => `Removido ${day}`,
    left: (name: string, day: string) => `${name} saiu do app ${day}. A conversa ficou só para leitura.`,
    unsent: "Você escreveu isto e não enviou:",
  },
  /** The folder of a bot was deleted, moved, or given another name. */
  noFolder: {
    hint: "Sem pasta no computador",
    situation: "Sem pasta",
    head: "Pasta",
    says: (name: string) => `${name} está sem pasta.`,
    /** Its path comes between the two. */
    was: "A pasta",
    gone: "foi apagada, movida ou mudou de nome no computador.",
    then: (name: string) => `Se você a colocar de volta no mesmo lugar, o trabalho continua. Em outra pasta, ${name} esquece o que vocês conversaram.`,
    choose: "Escolher outra pasta",
    /** Said when the owner writes to it. */
    waits: "Sua mensagem espera a pasta.",
  },
  /** A bot that gave no sign since the owner wrote. */
  silent: {
    hint: "Ainda sem resposta",
    head: "Sem resposta",
    says: (name: string) => `${name} ainda não respondeu.`,
    why: "Pode ser só demora. Mas o Claude do computador também pode ter saído da sua conta.",
    steps: (name: string) => ["No computador, abra o Claude Code e mande uma mensagem.", "Se ele pedir, entre na sua conta.", `Volte aqui e escreva de novo para ${name}.`],
  },
  /** On the page about a folder of the owner's. */
  pauseThem: {
    one: (name: string) => `Pausar ${name}`,
    all: (n: number) => `Pausar os ${n} bots`,
    says: "O que já começou para agora.",
    onePaused: (name: string) => `${name} está em pausa`,
    allPaused: "Os bots estão em pausa",
    then: "Nada começa até você retomar.",
  },
  /** The page of a channel. A channel's name arrives with its mark, isolated; the names of bots arrive isolated. */
  channelPage: {
    title: "Novo canal",
    edit: (channel: string) => `Editar ${channel}`,
    make: "Criar canal",
    making: "Criando",
    save: "Salvar",
    saving: "Salvando",
    saved: "Canal salvo.",
    reset: "Descartar",
    wasReset: "Voltou ao que era.",
    lost: "As mudanças não foram salvas.",
    removing: "Apagando",
    removed: (channel: string) => `${channel} foi apagado.`,
    preview: "Como aparece no início",
    name: "Nome",
    placeholder: "#nome",
    nobody: "Ninguém ainda",
    more: (n: number) => `mais ${n}`,
    members: {
      title: "Quem participa",
      count: (n: number, max: number) => `${n} de ${max}`,
      full: "São oito bots, o máximo. Para colocar outro, tire um.",
    },
    missing: {
      both: "Falta o nome e pelo menos dois bots.",
      name: "Falta o nome.",
      bots: (n: number) => (n === 1 ? "Escolha mais um bot." : "Escolha pelo menos dois bots."),
    },
    taken: (channel: string) => `Já existe um canal chamado ${channel}. Escolha outro nome.`,
    /** Fewer than two bots in the space. `only`: the one that is there. */
    few: {
      head: "Canal",
      says: "Um canal junta dois bots ou mais.",
      what: (only: string | null) => (only === null ? "Por enquanto nenhum bot está aqui." : `Por enquanto só ${only} está aqui.`),
      make: (n: number) => (n === 1 ? "Crie outro bot e volte." : "Crie dois e volte."),
    },
    limit: {
      head: "Sem lugar",
      says: "Bots e canais já somam 100, o máximo.",
      what: "Contam os de todos os espaços. Apague um canal ou remova um bot que você não usa mais.",
      go: "Ver o início",
    },
    /** The service did not do what was asked. */
    failed: {
      notMade: "O canal não foi criado, e o que você preencheu continua aqui.",
      notSaved: "As mudanças não foram salvas, e continuam aqui.",
      makeRoom: "Apague um canal ou remova um bot que você não usa mais. Depois, tente de novo.",
      gone: "Um destes bots não está mais aqui.",
      channelGone: "Este canal não está mais aqui.",
      channelOrBotGone: "Este canal, ou um destes bots, não está mais aqui.",
      notOffered: "Este serviço não cria nem muda canais agora.",
    },
    /** The same, after the owner left the page. */
    away: {
      notMade: (channel: string, why: string) => `${channel} não foi criado. ${why}`,
      notSaved: (channel: string, why: string) => `As mudanças de ${channel} não foram salvas. ${why}`,
      notRemoved: (channel: string, why: string) => `${channel} não foi apagado. ${why}`,
    },
    removal: {
      title: "Este canal",
      name: "Apagar o canal",
      says: "A conversa some. Os bots ficam.",
      goes: "Sai",
      goesWhat: "O canal e toda a conversa dele. Não dá para trazer de volta.",
      stays: "Fica",
      staysWhat: (n: number) => (n === 1 ? "O bot, com a pasta e a conversa dele com você." : `Os ${n} bots, com as pastas e as conversas deles com você.`),
      remove: (channel: string) => `Apagar ${channel}`,
      confirm: "Confirmar: apagar",
      again: "Tentar de novo: apagar",
      cancel: "Cancelar",
      failed: (why: string) => `O canal não foi apagado. ${why}`,
    },
    /** In a channel where nothing was said yet. */
    reads: (names: string, n: number) => `${names} ${plural(n, "lê", "leem")} o que você escrever aqui.`,
  },
};

export type Catalog = typeof ptBR;
