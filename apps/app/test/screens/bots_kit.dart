import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/ui/asking.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// What the tests of the pages that make and edit a bot share: a space with folders, and a service that answers.

const makesOnly = {AbilityKnown.makeBots};
const ways = BotSettings(
  folder: FolderPath('Projetos/convites'),
  acts: ActsKnown.directly,
  publishes: PublishesKnown.asksToSend,
  strength: StrengthKnown.strongest,
);

const _look = Look(
  shape: ShapeKnown.arch,
  color: BotColorKnown.iris,
  eyes: EyesKnown.line,
  mouth: MouthKnown.straight,
  cheek: CheekKnown.plain,
  temperament: TemperamentKnown.shy,
);

/// Íris and Vega, a channel with both, and a service that does [abilities].
ClientState oficina({
  Set<AbilityKnown>? abilities,
  List<Bot>? bots,
  bool hadBots = true,
  BotActivity activity = BotActivityKnown.idle,
  bool? paused,
  int devices = 1,
}) {
  final all =
      bots ??
      [
        Bot(
          botId: botNamed('Íris'),
          name: 'Íris',
          job: 'Alertas',
          role: '',
          look: _look,
          pinned: false,
          activity: activity,
          paused: paused,
        ),
        bot('Vega', job: 'Fotos'),
      ];
  return space(
    all,
    channels: [
      if (all.length > 1) channel('suporte', 'suporte', ['Íris', 'Vega']),
    ],
  ).copyWith(
    abilities: abilities,
    hadBots: (hadBots,),
    spaces: const [Space(spaceId: SpaceId('space-1'), name: 'Oficina')],
    settings: {for (final each in all) each.botId: const SettingsRead(settings: ways, isStale: false)},
    devices: ([for (var i = 0; i < devices; i++) _device(i)],),
  );
}

/// An owner who never had a bot.
ClientState nobody({bool hadBots = false}) => oficina(bots: const [], hadBots: hadBots);

Device _device(int i) => Device(
  clientId: ClientId('client-$i'),
  name: 'Aparelho $i',
  addedAt: minutesBefore(60 * 24),
  lastSeenAt: minutesBefore(i),
  way: DeviceWayKnown.values.first,
  noticed: true,
);

FolderEntry folder(String name, {FolderState state = FolderStateKnown.free, bool git = false, String? bot}) =>
    FolderEntry(name: FolderName(name), state: state, git: git, botId: bot == null ? null : botNamed(bot));

/// The owner's home, by path.
final home = <String, List<FolderEntry>>{
  '': [
    folder('Documentos', state: FolderStateKnown.openOnly),
    folder('FoldBots', state: FolderStateKnown.openOnly),
    folder('Projetos', state: FolderStateKnown.openOnly),
  ],
  'FoldBots': [],
  'Documentos': [folder('Contratos'), folder('Inverno', state: FolderStateKnown.holdsBot)],
  'Documentos/Contratos': [],
  'Documentos/Inverno': [],
  'Projetos': [
    folder('cartazes'),
    folder('convites', state: FolderStateKnown.takenByBot, bot: 'Íris'),
    folder('ferramentas', state: FolderStateKnown.openOnly),
    folder('loja', git: true),
  ],
  'Projetos/cartazes': [],
  'Projetos/ferramentas': [folder('serra')],
  'Projetos/loja': [],
};

/// A client whose service answers what is read. What the owner asks to be done, each test answers.
final class Served {
  Served(ClientState state, {this.folders}) : client = FakeClient(state);
  final FakeClient client;
  final Map<String, List<FolderEntry>>? folders;

  /// Reads that are refused, by path.
  final refused = <String, CommandRejected>{};
  final _answered = <CommandId>{};

  /// Answers every read so far. True when there was one.
  bool answer() {
    var any = false;
    for (final CommandEnvelope(:commandId, :command) in [...client.sentCommands]) {
      if (_answered.contains(commandId)) continue;
      switch (command) {
        case ReadFolders(:final path):
          final at = path?.value ?? '';
          final refusal = refused[at];
          final there = (folders ?? home)[at];
          client.reply(
            commandId,
            refusal ??
                (there == null
                    ? const CommandRejected(
                        reason: CommandRejectionKnown.folderRefused,
                        folderProblem: FolderProblemKnown.missing,
                      )
                    : FoldersRead(folders: there, more: false)),
          );
        case ReadBotSettings(:final botId):
          client.reply(commandId, BotSettingsRead(botId: botId, settings: ways));
        default:
          continue;
      }
      _answered.add(commandId);
      any = true;
    }
    return any;
  }

  /// The service made the bot that was asked for last: it is in the space, and the answer says so.
  void makes({String folder = 'FoldBots/textos'}) {
    final asked = client.commandsOf<MakeBot>().last;
    final made = Bot(
      botId: const BotId('bot-made'),
      name: asked.name,
      job: asked.job,
      role: asked.role ?? '',
      look: asked.look,
      pinned: false,
      activity: BotActivityKnown.idle,
    );
    final its = Channel(
      channelId: const ChannelId('talk-made'),
      name: null,
      botIds: [made.botId],
      unread: 0,
      readUpTo: null,
      lastMessage: null,
    );
    client
      ..change((s) => s.copyWith(bots: [...s.bots, made], channels: [...s.channels, its]))
      ..reply(client.idOf<MakeBot>(), BotMade(botId: made.botId, channelId: its.channelId, folder: FolderPath(folder)));
  }

  void refuse<C extends Command>(CommandRejection reason, {FolderProblem? problem, String? bot}) => client.reply(
    client.idOf<C>(),
    CommandRejected(reason: reason, folderProblem: problem, botId: bot == null ? null : botNamed(bot)),
  );
}

/// Nothing moves by itself, so that a page where something goes on settles too.
void holdStill(WidgetTester tester) {
  tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(disableAnimations: true);
  addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
}

/// Lets what was asked be read, until nothing more is.
Future<void> settle(WidgetTester tester, Served served) async {
  await tester.pumpAndSettle();
  while (served.answer()) {
    await tester.pumpAndSettle();
  }
}

/// The text without the marks that keep each name's direction to itself.
String plain(String text) =>
    text.replaceAll(RegExp('[\u2066-\u2069\u200b]'), '').replaceAll(RegExp(r'\s+'), ' ').trim();

String _words(Element of) {
  final words = <String>[];
  void visit(Element element) {
    final widget = element.widget;
    if (widget is Visibility && !widget.visible) return;
    if (widget is Offstage && widget.offstage) return;
    if (widget is RichText) words.add(widget.text.toPlainText(includePlaceholders: false));
    if (widget is EditableText) words.add(widget.controller.text);
    element.visitChildren(visit);
  }

  visit(of);
  return plain(words.join(' '));
}

/// All that is on screen, in the order of the page.
String onScreen(WidgetTester tester) => _words(tester.binding.rootElement!);
String wordsIn(WidgetTester tester, Finder finder) => _words(finder.evaluate().single);

void sees(WidgetTester tester, String text) => expect(onScreen(tester), contains(text));
void seesNot(WidgetTester tester, String text) => expect(onScreen(tester), isNot(contains(text)));

String _called(Element element) => plain((element.widget as Press).label ?? _words(element));

/// The button that says [name], or whose words begin with it.
Finder button(Pattern name) => find.byElementPredicate(
  (element) =>
      element.widget is Press && (name is String ? _called(element) == name : _called(element).startsWith(name)),
  description: 'button "$name"',
);

/// Whether a screen reader calls the only button of [name] off.
bool isOff(WidgetTester tester, Pattern name) => tester.widget<Press>(button(name)).dim;

/// The field that a screen reader calls [name].
Finder field(Pattern name) => find.byElementPredicate((element) {
  if (element.widget is! EditableText) return false;
  var label = '';
  element.visitAncestorElements((each) {
    if (each.widget case Semantics(properties: SemanticsProperties(label: final said?))) label = plain(said);
    return label.isEmpty;
  });
  return name is String ? label == name : label.startsWith(name);
}, description: 'field "$name"');

String writtenIn(WidgetTester tester, Pattern name) => tester.widget<EditableText>(field(name)).controller.text;
bool isFocused(WidgetTester tester, Finder control) {
  final focus = FocusManager.instance.primaryFocus?.context;
  if (focus == null) return false;
  final element = control.evaluate().single;
  var found = identical(focus, element);
  focus.visitAncestorElements((each) => !(found |= identical(each, element)));
  return found;
}

extension Does on WidgetTester {
  AppRouter get router => widget<RouterScope>(find.byType(RouterScope)).router;

  /// An address that is opened, as from a link.
  Future<void> go(AppRoute to) async {
    router.go(to, beside: false);
    await pumpAndSettle();
  }

  Future<void> does(Finder finder, [Served? served]) async {
    await ensureVisible(finder);
    await pump();
    await tap(finder);
    served == null ? await pumpAndSettle() : await settle(this, served);
  }

  Future<void> write(Pattern name, String text) async {
    await ensureVisible(field(name));
    await enterText(field(name), text);
    await pump();
  }

  Future<void> enter() async {
    await testTextInput.receiveAction(TextInputAction.done);
    await pumpAndSettle();
  }

  /// Until a standing question takes an answer.
  Future<void> armed() async {
    await pump();
    await pump();
    await pump(Asking.armed);
    await pump();
  }

  /// Until what was said in passing is gone.
  Future<void> hushed() => pumpAndSettle(const Duration(seconds: 4));
}
