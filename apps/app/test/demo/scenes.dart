import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart' show aBot, aChannel, aMessage, aState, sampleTime;

import '../kit.dart';

/// Made-up spaces, by name.
final Map<String, ClientState Function()> scenes = {
  'ordinary': ordinary,
  'lume': lume,
  'many': many,
  'none': () => space(const []),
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
  BotRequest ask(String id, String prompt, String yes, String no) => BotRequest(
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
      ask('nilo', 'Aplico a correção em search.ts?', 'Aplicar', 'Deixar como está'),
      ask('pipa', 'O foco volta ao botão?', 'Voltar', 'Deixar'),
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
