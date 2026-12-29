import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart' show aBot, aChannel, aMessage, aPicture, aRoutine, aState, sampleTime;

import '../kit.dart';
import '../screens/routines/routines_kit.dart';
import '../screens/tasks/tasks_kit.dart';
import '../screens/update_kit.dart' show updates;

/// Made-up spaces, by name.
final Map<String, ClientState Function()> scenes = {
  'ordinary': ordinary,
  'lume': lume,
  'many': many,
  'pictures': pictures,
  'owner-pictures': ownerPictures,
  'tasks': tasks,
  'tasks-ended': () => tasks(silent: true),
  'routines': routines,
  'routines-first': () => withRoutines(const []),
  'none': () => space(const []),
  'quiet': () => space([bot('Pipa', job: 'Site'), bot('Bento', job: 'Convites'), bot('Tuca')]),
};

/// One of each: a bot that asks, one that stopped, two at work, and the rest.
ClientState ordinary() => space(
  [
    bot('Bento', job: 'Convites', activity: BotActivityKnown.awaitingApproval),
    bot('Pipa', job: 'Site', activity: BotActivityKnown.error, color: BotColorKnown.iris),
    bot('Coral', job: 'Fotos', activity: BotActivityKnown.working, color: BotColorKnown.pitanga),
    bot('Nino', activity: BotActivityKnown.rateLimited, color: BotColorKnown.sky),
    bot('Tuca', job: 'Compras', activity: BotActivityKnown.done, color: BotColorKnown.leaf),
    bot('Lila', activity: BotActivityKnown.paused, color: BotColorKnown.grape),
    bot('Caju', job: 'Contas da casa', color: BotColorKnown.sun),
  ],
  talks: [
    talk('Bento', last: _from('Bento', 'Achei 48 convidados na planilha.', 9)),
    talk('Pipa', last: _from('Pipa', 'Não consegui publicar o site.', 22), unread: 1),
    talk('Coral', last: _from('Coral', 'Separando as fotos por data', 1)),
    talk('Nino', last: said('e a previsão de amanhã?', minutes: 3)),
    talk('Tuca', last: _from('Tuca', 'Lista pronta: **12 itens**, em `compras.md`', 40), unread: 2),
    talk('Lila', last: _from('Lila', 'Até logo!', 60 * 30)),
    talk('Caju', last: _from('Caju', 'A conta de luz vence na sexta.', 60 * 80)),
  ],
  channels: [
    channel(
      'casa',
      'casa',
      ['Tuca', 'Caju', 'Lila'],
      last: _from('Caju', 'Juntei tudo em uma lista só.', 120),
      unread: 3,
    ),
  ],
  requests: [asks('Bento', 'Posso enviar os 48 convites agora?')],
);

/// What the pictures of the approved design show: favourites, and a conversation with a table, a patch and a request.
ClientState lume() {
  Bot of(String id, String job, String name, BotColor color, BotActivity activity, {bool pinned = false}) => aBot(
    id,
    name: name,
    job: job,
    role: 'Cuida de ${job.toLowerCase()}',
    look: bot(name, color: color).look,
    pinned: pinned,
    activity: activity,
  );
  final bots = [
    of('nilo', 'API', 'Nilo', BotColorKnown.pitanga, BotActivityKnown.awaitingApproval, pinned: true),
    of('pipa', 'Interface', 'Pipa', BotColorKnown.sky, BotActivityKnown.awaitingApproval, pinned: true),
    of('iris', 'Revisão', 'Íris', BotColorKnown.iris, BotActivityKnown.idle, pinned: true),
    of('vega', 'Testes', 'Vega', BotColorKnown.sun, BotActivityKnown.working),
    of('nina', 'Dados', 'Nina', BotColorKnown.leaf, BotActivityKnown.working),
    of('tome', 'Build', 'Tomé', BotColorKnown.grape, BotActivityKnown.working),
    of('lola', 'Agenda', 'Lola', BotColorKnown.leaf, BotActivityKnown.idle),
  ];
  const said = [
    ('nilo', 'A chamada chega com `size=0`. No serviço, a consulta recebe 20. Reproduzi com estes dois casos.'),
    ('nilo', '```\nsize    esperado    recebido\n0       0           20\n1       1            1\n```'),
    ('nilo', 'O desvio aparece entre a leitura dos parâmetros e a criação da consulta.'),
    (null, 'O limite 0 está virando 20. Preserve o zero e cubra esse caso com um teste.'),
    (
      'nilo',
      'Reproduzi o erro em `src/pagination.ts`. O operador `||` substituía o zero pelo limite padrão.\n\n'
          '```diff\n--- a/src/pagination.ts\n+++ b/src/pagination.ts\n@@ -4 +4 @@\n'
          '-const limit = size || 20;\n+const limit = size ?? 20;\n```\n\n'
          'Agora o valor padrão só entra quando o parâmetro é `null` ou `undefined`.',
    ),
    (null, 'Confere se a busca também usa esse padrão.'),
    ('nilo', 'Encontrei o mesmo caso em `search.ts`, na linha 42. O teste com limite zero falhou lá também.'),
  ];
  final messages = [
    for (final (i, (by, text)) in said.indexed)
      aMessage('m$i', channel: 'talk-nilo', bot: by, text: text, sentAt: sampleTime(i * 60)),
    for (final (id, text) in const [
      ('pipa', 'Foco ao fechar o menu'),
      ('iris', 'Revisei o diff da busca.'),
      ('vega', 'Rodando a suíte web'),
      ('nina', 'Comparando índices de busca'),
      ('tome', 'Compilando o cliente'),
      ('lola', 'A rotina começa às 18h.'),
    ])
      aMessage('last-$id', channel: 'talk-$id', bot: id, text: text, sentAt: sampleTime(300)),
  ];
  return aState(
    space: 'Lume',
    bots: bots,
    channels: [
      for (final bot in bots)
        aChannel(
          'talk-${bot.botId.value}',
          bots: [bot.botId.value],
          last: messages.lastWhere((message) => message.channelId == ChannelId('talk-${bot.botId.value}')),
        ),
    ],
    messages: messages,
    requests: [
      _ask('nilo', 'Aplico a correção em search.ts?', 'Aplicar', 'Deixar como está'),
      _ask('pipa', 'O foco volta ao botão?', 'Voltar', 'Deixar'),
    ],
  ).copyWith(
    spaces: const [Space(spaceId: SpaceId('space-1'), name: 'Lume')],
    settings: {
      const BotId('nilo'): const SettingsRead(
        isStale: false,
        settings: BotSettings(
          folder: FolderPath('src/api'),
          acts: ActsKnown.directly,
          publishes: PublishesKnown.asksToSend,
          strength: StrengthKnown.strongest,
        ),
      ),
    },
  );
}

/// The pictures of [pictures], by their files: the size of each.
const pictureSizes = {'wide': (1600, 900), 'tall': (900, 1600), 'small': (96, 96)};

/// What a bot shows: a picture on a line of its own, one in a sentence, one on its way and one that cannot be had, and an
/// old message that the service kept as it was written.
ClientState pictures() {
  const wide = 'Sugestão de indicador de bot trabalhando';
  const tall = 'A tela inteira no telefone';
  const small = 'o ícone';
  const coming = 'O mesmo indicador no tema claro';
  const lost = 'Rascunho antigo';
  const first = 'Desenhei uma sugestão:\n\n$wide\n\nO ponto pulsa enquanto o bot trabalha. Usei $small que já existe.';
  const second = '$tall\n\n$coming\n\n$lost';
  const old = 'Antes eu tinha mandado assim:\n\n![Primeiro rascunho](/home/eu/.cache/rascunho.png)';
  final messages = [
    aMessage('old', channel: 'c1', bot: 'nilo', text: old),
    aMessage('ask', channel: 'c1', text: 'Me mostra como ficaria?', sentAt: sampleTime(60)),
    aMessage('m1', channel: 'c1', bot: 'nilo', text: first, sentAt: sampleTime(120), fileCount: 2),
    aMessage('m2', channel: 'c1', bot: 'nilo', text: second, sentAt: sampleTime(180), fileCount: 3),
  ];
  MessageFile of(String id, String text, String words) =>
      aPicture(id, of: text, words: words, width: pictureSizes[id]!.$1, height: pictureSizes[id]!.$2);
  return aState(
    bots: [
      aBot(
        'nilo',
        name: 'Nilo',
        job: 'Interface',
        look: bot('Nilo', color: BotColorKnown.leaf).look,
      ),
    ],
    channels: [
      aChannel('c1', bots: ['nilo'], last: messages.last),
    ],
    messages: messages,
  ).copyWith(
    files: const HeldFiles()
        .withFiles(const MessageId('m1'), [of('wide', first, wide), of('small', first, small)])
        .withFiles(const MessageId('m2'), [
          of('tall', second, tall),
          aPicture('coming', of: second, words: coming, state: FileStateKnown.coming),
          aPicture('lost', of: second, words: lost, missing: FileMissingKnown.outside),
        ]),
  );
}

/// 500 conversations, to scroll and to measure.
ClientState many() {
  const activities = [
    BotActivityKnown.idle,
    BotActivityKnown.idle,
    BotActivityKnown.done,
    BotActivityKnown.idle,
    BotActivityKnown.working,
    BotActivityKnown.idle,
    BotActivityKnown.paused,
    BotActivityKnown.idle,
  ];
  final names = [for (var i = 0; i < 500; i++) 'Bot ${i + 1}'];
  return space(
    [
      for (final (i, name) in names.indexed)
        bot(
          name,
          job: i.isEven ? 'Tarefa ${i + 1}' : null,
          activity: activities[i % activities.length],
          color: BotColorKnown.values[i % BotColorKnown.values.length],
        ),
    ],
    talks: [
      for (final (i, name) in names.indexed)
        talk(name, last: _from(name, 'Mensagem ${i + 1}, com uma linha que não cabe inteira aqui', i), unread: i % 5),
    ],
  );
}

MessagePreview _from(String name, String text, int minutes) => said(
  text,
  minutes: minutes,
  author: BotAuthor(botId: botNamed(name)),
);

/// The tasks of the drawing, by today's clock: one of each state, and a channel where three bots have one. [silent]:
/// that of Vega failed, and it did not say why.
ClientState tasks({bool silent = false}) {
  final now = DateTime.now();
  const entrega = ChannelId('entrega');
  Message said(String id, int ago, String bot, String text, {ChannelId? channel}) => aMessage(
    id,
    channel: (channel ?? talkOf(bot)).value,
    bot: bot,
    text: text,
    sentAt: before(ago, now: now),
  );
  Message asked(String id, int ago, String bot, String text, {ChannelId? channel}) => aMessage(
    id,
    channel: (channel ?? talkOf(bot)).value,
    text: text,
    sentAt: before(ago, now: now),
  );
  final suiteNow = silent
      ? suite(
          outcome: const FailedTask(why: TaskFailureKnown.botFailed, saidWhy: false),
          attempt: 3,
          now: now,
        )
      : suite(now: now);
  Task inEntrega(String bot, String title, List<String> steps, int done, {TaskState? state}) => taskOf(
    'entrega-$bot',
    bot,
    title,
    steps, //
    done: done,
    state: state ?? const TaskStateRunning(),
    channel: entrega,
    now: now,
  );
  final state = withTasks(
    [
      for (final task in drawn(now: now)) task.taskId == suiteNow.taskId ? suiteNow : task,
      inEntrega(
        'nilo',
        'Preservar o limite zero', //
        ['Reproduzir', 'Corrigir a paginação', 'Corrigir a busca', 'Rodar os testes'],
        2,
        state: silent ? waits(SuspendReasonKnown.stepsLeft) : null,
      ),
      inEntrega('vega', 'Rodar a suíte web', suiteSteps, 2),
      inEntrega('iris', 'Revisar o que entrou', ['Ler o diff', 'Conferir os testes'], 1),
    ],
    channels: [
      aChannel('entrega', name: 'entrega', bots: ['nilo', 'vega', 'iris']),
    ],
    requests: [_ask('nilo', 'Aplico a correção em search.ts?', 'Aplicar', 'Deixar como está')],
    messages: [
      asked('v1', 30, 'vega', requestsOfDrawn['suite']!),
      said('v2', 29, 'vega', 'Vou rodar tudo e te conto no fim.'),
      asked('n1', 41, 'nilo', requestsOfDrawn['limite']!),
      said('n2', 40, 'nilo', 'Encontrei o mesmo caso em `search.ts`. O teste com limite zero falhou lá também.'),
      asked('i1', 200, 'iris', 'Revise a mudança na busca.'),
      said('i2', 199, 'iris', 'Vou ler o diff inteiro antes de comentar.'),
      said('i3', 181, 'iris', 'Revisei. A ordenação agora usa o ID como desempate. Por mim, pode entrar.'),
      asked('e1', 33, 'vega', 'O que falta para a versão de sexta?', channel: entrega),
      said('e2', 32, 'vega', 'Falta a suíte web. Doze dos dezoito testes já passaram.', channel: entrega),
      said('e3', 31, 'nilo', 'A paginação está pronta. A busca espera o seu sim.', channel: entrega),
      said('e4', 30, 'iris', 'Revisei o que já entrou. Por mim, pode sair.', channel: entrega),
    ],
  );
  return state.copyWith(update: updates['offer']!());
}

/// The routines of the drawing, by today's clock, and two more: one that runs now, and one whose bot left its channel.
/// The first wrote in its conversation, and another device made one.
ClientState routines() {
  final now = DateTime.now();
  final runs = runOf(
    'now',
    'agora',
    'Vega',
    before(2, now: now),
    work('Vega', before(2, now: now), state: const TaskStateRunning()),
    cause: RunCauseKnown.owner,
  );
  final asks = runOf('asks', 'pergunta', 'Íris', before(50, now: now), asking('Íris', before(50, now: now)));
  final late = morningRuns(now: now).last;
  final state = withRoutines(
    [
      ...drawnRoutines(now: now),
      planned('agora', 'Vega', 'Conferir a busca', 'Rode os testes da busca.', weekly(workdays, 13), openRun: runs),
      planned('pergunta', 'Íris', 'Revisar o que entrou', 'Revise o que entrou.', weekly(workdays, 7), openRun: asks),
      planned(
        'saiu',
        'Tomé',
        'Avisos da equipe',
        'Conte o que falta para sexta.',
        weekly(workdays, 16),
        channel: entrega,
        state: const RoutinePause(why: PauseReasonKnown.botLeftChannel),
      ),
      aRoutine(
        'nova',
        bot: 'bot-Nilo',
        channel: 'talk-Nilo',
        name: 'Limpar os rascunhos',
        text: 'Apague os rascunhos com mais de um mês.',
        schedule: weekly([WeekdayKnown.sunday], 22, zone: const ZoneName('Europe/Lisbon')),
        nextAt: dayAt(3, 19, now: now),
        notices: [
          RoutineNotice(
            noticeId: const RoutineNoticeId('n1'),
            clientId: const ClientId('device-Notebook'),
            deviceName: 'Notebook',
            what: RoutineWritingKnown.created,
            at: before(10, now: now),
          ),
        ],
      ),
    ],
    runs: {
      'manha': morningRuns(now: now),
      'suite': suiteRuns(now: now),
      'agora': [runs],
      'pergunta': [asks],
    },
  );
  final nilo = talkWith('Nilo');
  final wrote = Message(
    messageId: const MessageId('r1'),
    channelId: nilo,
    author: const RoutineAuthor(routineId: RoutineId('manha')),
    text: state.routines[const RoutineId('manha')]!.plan.text,
    sentAt: (late.progress as RunWork).startedAt,
    state: MessageStateKnown.complete,
    attachments: const [],
    routine: RoutineMark(name: 'Resumo da manhã', dueAt: late.dueAt, lateWhy: RunObstacleKnown.computerOff),
  );
  final answer = aMessage(
    'r2',
    channel: nilo.value,
    bot: botNamed('Nilo').value,
    text: 'Duas mudanças entraram ontem: a paginação e a busca. Nada está parado.',
    sentAt: (late.progress as RunWork).startedAt,
  );
  return state.copyWith(
    histories: {
      ...state.histories,
      nilo: History([wrote, answer], hasOlder: false),
    },
  );
}

BotRequest _ask(String id, String prompt, String yes, String no) => BotRequest(
  requestId: BotRequestId('ask-$id'),
  botId: BotId(id),
  channelId: ChannelId('talk-$id'),
  openedAt: sampleTime(480),
  machine: 'lume',
  title: 'Question',
  summary: ClaimedSummary(prompt),
  reason: null,
  detail: Questions(
    questions: [
      Question(
        header: '',
        prompt: prompt,
        options: [
          QuestionOption(label: yes, description: ''),
          QuestionOption(label: no, description: ''),
        ],
        multiple: false,
        ownWords: false,
        required_: true,
      ),
    ],
  ),
  approvals: const [ApprovalKnown.reply],
  refusals: const [RefusalKnown.dismiss],
  recommended: null,
);

ClientState ownerPictures() {
  const text = 'Você pode ajustar o contraste deste gráfico?\n📷';
  final message = aMessage('sent', channel: 'c1', text: text, fileCount: 1, sentAt: sampleTime(120));
  return aState(
    bots: [
      aBot(
        'nilo',
        name: 'Nilo',
        job: 'Interface',
        look: bot('Nilo', color: BotColorKnown.leaf).look,
      ),
    ],
    channels: [
      aChannel('c1', bots: ['nilo'], last: message),
    ],
    messages: [
      aMessage('before', channel: 'c1', bot: 'nilo', text: 'Pode mandar o gráfico aqui.'),
      message,
    ],
  ).copyWith(
    files: const HeldFiles().withFiles(const MessageId('sent'), [
      aPicture('wide', of: text, words: '📷', width: 1600, height: 900),
    ]),
  );
}
