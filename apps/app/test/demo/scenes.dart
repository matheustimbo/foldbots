import 'package:app/store/stand_in.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../kit.dart';

/// Made-up spaces, by name.
final Map<String, ClientState Function()> scenes = {'ordinary': ordinary, 'many': many, 'none': () => space(const [])};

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
