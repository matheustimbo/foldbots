import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../../kit.dart';

/// A space with the tasks of the drawing: one of each state that the owner can meet.

const _roles = [
  ('nilo', 'API', 'Nilo', BotColorKnown.pitanga, BotActivityKnown.awaitingApproval),
  ('pipa', 'Interface', 'Pipa', BotColorKnown.sky, BotActivityKnown.idle),
  ('iris', 'Revisão', 'Íris', BotColorKnown.iris, BotActivityKnown.idle),
  ('vega', 'Testes', 'Vega', BotColorKnown.sun, BotActivityKnown.working),
  ('nina', 'Dados', 'Nina', BotColorKnown.leaf, BotActivityKnown.rateLimited),
  ('tome', 'Build', 'Tomé', BotColorKnown.grape, BotActivityKnown.working),
  ('lola', 'Agenda', 'Lola', BotColorKnown.leaf, BotActivityKnown.working),
];

ChannelId talkOf(String bot) => ChannelId('talk-$bot');

Suspension waits(SuspendReason reason) => Suspension(reason: reason);

/// [ago] in minutes before now, on the device's clock when [now] is given.
Timestamp before(int ago, {DateTime? now}) =>
    Timestamp('${(now ?? noon).toUtc().subtract(Duration(minutes: ago)).toIso8601String().split('.').first}Z');

/// A task of [bot] in its own conversation, begun [began] minutes ago, with a step done every five minutes.
Task taskOf(
  String id,
  String bot,
  String title,
  List<String> steps, {
  int done = 0,
  TaskState state = const TaskStateRunning(),
  TaskOutcome? outcome,
  int attempt = 1,
  int began = 30,
  int since = 4,
  int? resumed,
  ChannelId? channel,
  DateTime? now,
}) => Task(
  taskId: TaskId(id),
  botId: BotId(bot),
  channelId: channel ?? talkOf(bot),
  messageId: MessageId('ask-$id'),
  origin: const TaskOriginMessage(),
  title: title,
  state: outcome == null ? state : const TaskStateFinished(),
  steps: [
    for (final (at, text) in steps.indexed)
      TaskStep(
        text: text,
        doneAt: at < done ? before(began - 5 * (at + 1), now: now) : null,
      ),
  ],
  attempt: attempt,
  createdAt: before(began, now: now),
  since: before(since, now: now),
  resumedAt: resumed == null ? null : before(resumed, now: now),
  outcome: outcome,
);

const suiteSteps = [
  'Preparar o ambiente',
  'Rodar os testes de tela',
  'Rodar os testes de teclado',
  'Escrever o resumo',
];

Task suite({
  int done = 2,
  TaskState state = const TaskStateRunning(),
  TaskOutcome? outcome,
  int attempt = 1,
  DateTime? now,
}) => taskOf(
  'suite',
  'vega',
  'Rodar a suíte web',
  suiteSteps,
  done: done,
  state: state,
  outcome: outcome,
  attempt: attempt,
  now: now,
);

/// Those of the drawing, as of [now].
List<Task> drawn({DateTime? now}) => [
  taskOf(
    'limite',
    'nilo',
    'Preservar o limite zero',
    ['Reproduzir o erro', 'Corrigir a paginação', 'Corrigir a busca', 'Rodar os testes'],
    done: 2,
    state: waits(SuspendReasonKnown.awaitingAuthorization),
    began: 40,
    now: now, //
  ),
  taskOf(
    'foco',
    'pipa',
    'Devolver o foco ao menu',
    ['Reproduzir no teclado', 'Guardar o botão', 'Devolver o foco', 'Conferir no celular'],
    done: 2,
    state: waits(SuspendReasonKnown.stepsLeft),
    began: 38,
    now: now, //
  ),
  suite(now: now),
  taskOf(
    'indices',
    'nina',
    'Comparar os índices da busca',
    ['Medir o atual', 'Medir o novo', 'Comparar'],
    done: 2,
    state: waits(SuspendReasonKnown.rateLimited),
    began: 28,
    now: now, //
  ),
  taskOf(
    'cliente',
    'tome',
    'Gerar o pacote do cliente',
    ['Ler os tipos', 'Gerar os tipos', 'Gerar o pacote'],
    done: 2,
    began: 26,
    resumed: 14,
    now: now, //
  ),
  taskOf('agenda', 'lola', 'Organizar os scripts da agenda', [], state: const TaskStateWaiting(), began: 5, now: now),
  taskOf(
    'diff',
    'iris',
    'Revisar o diff da busca',
    ['Ler o diff', 'Conferir a ordenação', 'Escrever a revisão'],
    done: 3,
    outcome: const TaskOutcomeDone(),
    began: 200,
    since: 180,
    now: now, //
  ),
  taskOf(
    'filtros',
    'nilo',
    'Trocar a ordem dos filtros',
    ['Ler o catálogo', 'Ordenar os filtros', 'Gerar as páginas'],
    done: 2,
    outcome: const FailedTask(why: TaskFailureKnown.botFailed),
    attempt: 3,
    began: 240,
    since: 210,
    now: now, //
  ),
  taskOf(
    'exemplos',
    'pipa',
    'Reescrever os exemplos',
    ['Listar os exemplos', 'Reescrever os exemplos'],
    done: 1,
    outcome: const TaskOutcomeCancelled(),
    began: 1500,
    since: 1440,
    now: now, //
  ),
];

const requestsOfDrawn = {
  'suite': 'Rode a suíte web e me diga o que falhou.',
  'limite': 'O limite 0 está virando 20. Preserve o zero e cubra esse caso com um teste.',
  'filtros': 'Coloque os filtros do catálogo em ordem alfabética.',
};

/// The space, with [tasks] read. [offered]: the service has tasks.
ClientState withTasks(
  List<Task> tasks, {
  bool offered = true,
  List<BotRequest> requests = const [],
  List<Message>? messages,
  List<Channel> channels = const [],
}) {
  final bots = [
    for (final (id, job, name, color, activity) in _roles)
      aBot(
        id,
        name: name,
        job: job,
        look: bot(name, color: color).look,
        activity: activity,
      ),
  ];
  final state = aState(
    bots: bots,
    channels: [
      for (final bot in bots) aChannel(talkOf(bot.botId.value).value, bots: [bot.botId.value]),
      ...channels,
    ],
    messages:
        messages ?? [aMessage('m1', channel: 'talk-vega', bot: 'vega', text: 'Vou rodar tudo e te conto no fim.')],
    requests: requests,
    tasks: tasks,
  );
  return state.copyWith(
    abilities: offered ? {...state.abilities, AbilityKnown.tasks} : ({...state.abilities}..remove(AbilityKnown.tasks)),
    tasks: state.tasks.copyWith(
      ended: {...state.tasks.ended, for (final bot in bots) bot.botId: const TaskPages(isRead: true, hasOlder: false)},
      requests: {for (final MapEntry(:key, :value) in requestsOfDrawn.entries) TaskId(key): value},
    ),
  );
}
