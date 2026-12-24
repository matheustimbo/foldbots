import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../kit.dart';

/// A space where a channel can be made and changed, for the tests of its pages and for the pictures of them.

const newChannel = '#/novo-canal';
const site = ChannelId('site');
const editSite = '#/c/site/editar';

/// By what they do: Alertas, Bibliotecas, Compilação, …
const _team = [
  ('Vega', 'Medições', BotColorKnown.sun),
  ('Oto', 'Acessibilidade', BotColorKnown.sky),
  ('Íris', 'Alertas', BotColorKnown.iris),
  ('Duna', 'Bibliotecas', BotColorKnown.sand),
  ('Bento', 'Compilação', BotColorKnown.peach),
  ('Musgo', 'Documentação', BotColorKnown.leaf),
  ('Tomé', 'Infraestrutura', BotColorKnown.pitanga),
  ('Kiko', null, BotColorKnown.mint),
  ('Sol', 'Notas da versão', BotColorKnown.sun),
  ('Pipa', 'Testes do Android', BotColorKnown.sky),
  ('Jade', 'Traduções', BotColorKnown.leaf),
  ('Coral', 'Triagem', BotColorKnown.mint),
];

/// The names of the bots, in the order the page lists them.
const byJob = [
  'Oto', 'Íris', 'Duna', 'Bento', 'Musgo', 'Tomé', 'Kiko', 'Vega', 'Sol', 'Pipa', 'Jade', 'Coral', //
];

List<Bot> team([List<String>? only]) => [
  for (final (name, job, color) in _team)
    if (only == null || only.contains(name))
      bot(name, job: job, color: color, activity: name == 'Duna' ? BotActivityKnown.paused : BotActivityKnown.idle),
];

ClientState lume({List<Bot>? bots, List<Channel>? channels}) =>
    space(
      bots ?? team(),
      channels:
          channels ??
          [
            channel('site', 'site', ['Vega', 'Oto'], last: said('Podem deixar para segunda.', minutes: 900)),
            channel('versao', 'versão', ['Bento', 'Vega', 'Oto', 'Musgo', 'Pipa', 'Jade'], unread: 3),
          ],
    ).copyWith(
      spaces: const [Space(spaceId: SpaceId('space'), name: 'Lume')],
    );

/// As many bots and channels as there can be.
ClientState crowded(ClientState state) => state.copyWith(
  channels: [
    ...state.channels,
    for (var n = state.channels.length; n < conversationsMax; n++) channel('more-$n', 'canal $n', ['Pipa', 'Sol']),
  ],
);

/// The state with this of [site] in place of what it has.
ClientState siteWith(ClientState state, {String name = 'site', List<String> bots = const ['Vega', 'Oto']}) =>
    state.copyWith(
      channels: [for (final each in state.channels) each.channelId == site ? channel('site', name, bots) : each],
    );

/// What the service does of its own, as another device made it.
extension Elsewhere on FakeClient {
  void siteIs({String name = 'site', List<String> bots = const ['Vega', 'Oto']}) =>
      event(ChannelChanged(channel: channel('site', name, bots)));

  void removeSite() => event(const ChannelRemoved(channelId: site));

  /// The service made the channel that was asked for last: its news, and then the answer.
  void make() {
    final MakeChannel(:name, :botIds) = commandsOf<MakeChannel>().last;
    event(
      ChannelChanged(
        channel: Channel(
          channelId: const ChannelId('made'),
          name: name,
          botIds: botIds,
          unread: 0,
          readUpTo: null,
          lastMessage: null,
        ),
      ),
    );
    reply(idOf<MakeChannel>(), const ChannelMade(channelId: ChannelId('made')));
  }
}

/// The same bot under another name.
Bot named(Bot bot, String name) =>
    Bot(botId: bot.botId, name: name, role: bot.role, look: bot.look, pinned: bot.pinned, activity: bot.activity);
