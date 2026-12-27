import 'dart:ui' show CheckedState, Tristate;

import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/screens/talk/talk_watch.dart';
import 'package:app/store/select.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/reactions.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../app_kit.dart';

export 'package:app/words/words.dart' show t;
export 'package:foldbots_client/foldbots_client.dart';
export 'package:foldbots_client/testing.dart';

export '../../app_kit.dart' hide said, talk, asks;

// The conversation of the bot Bento, and what the tests of the talk screens put in it.

const talkId = ChannelId('c1');
const askId = BotRequestId('ask');

/// A client with Bento's conversation, [messages] and [requests] in it.
FakeClient bento({
  List<Message>? messages,
  List<BotRequest> requests = const [],
  BotActivity activity = BotActivityKnown.idle,
  List<Bot> others = const [],
  List<Channel> channels = const [],
}) {
  final client = FakeClient(
    aState(
      bots: [
        aBot('bento', name: 'Bento', activity: activity),
        ...others,
      ],
      channels: [
        aChannel('c1', bots: ['bento']),
        ...channels,
      ],
      messages: messages ?? [aMessage('m1', channel: 'c1', bot: 'bento', text: 'Oi. O que vamos fazer?')],
      requests: requests,
    ),
  );
  client.change((state) => state.copyWith(requests: [for (final request in requests) summaryAs(request)]));
  return client;
}

/// What the lists hold of a request, with its kind.
RequestSummary summaryAs(BotRequest request) => RequestSummary(
  requestId: request.requestId,
  botId: request.botId,
  channelId: request.channelId,
  openedAt: request.openedAt,
  title: request.title,
  summary: request.summary,
  kind: request.detail is Questions ? RequestKindKnown.questions : RequestKindKnown.runCommand,
);

const _refusals = [RefusalKnown.deny, RefusalKnown.denyWithNote, RefusalKnown.cancelTask];

extension KindsOfRequest on FakeClient {
  /// The service names the kind of every request [kind], or none.
  void kindIs(RequestKind? kind) => change(
    (state) => state.copyWith(
      requests: [
        for (final request in state.requests) RequestSummary.fromJson(request.toJson()..['kind'] = kind?.toJson()),
      ],
    ),
  );
}

/// Bento asks to push a branch.
BotRequest push({
  String id = 'ask',
  String command = 'git push origin fix/heic-arm64',
  RequestDetail? detail,
  String summary = 'Posso enviar a correção de HEIC?',
  String? reason,
  List<Approval> approvals = const [ApprovalKnown.approveOnce, ApprovalKnown.approveForSession],
  List<Refusal> refusals = _refusals,
  Recommendation? recommended,
  String bot = 'bento',
  String channel = 'c1',
}) => BotRequest(
  requestId: BotRequestId(id),
  botId: BotId(bot),
  channelId: ChannelId(channel),
  openedAt: sampleTime(60),
  machine: 'lume',
  title: 'May I run this command?',
  summary: ClaimedSummary(summary),
  reason: reason == null ? null : ClaimedReason(reason),
  detail:
      detail ??
      RunCommand(command: CommandLine(command), directory: const ClaimedPath('~/projetos/lume'), destination: const []),
  approvals: approvals,
  refusals: refusals,
  recommended: recommended,
);

Question question(
  String prompt, {
  List<String> options = const [],
  String header = '',
  bool multiple = false,
  bool ownWords = true,
  bool needed = true,
}) => Question(
  header: header,
  prompt: prompt,
  options: [for (final label in options) QuestionOption(label: label, description: '')],
  multiple: multiple,
  ownWords: ownWords,
  required_: needed,
);

/// Bento wants to know something.
BotRequest wonders(
  List<Question> questions, {
  String id = 'ask',
  Recommendation? recommended,
  String bot = 'bento',
  String channel = 'c1',
}) => push(
  id: id,
  bot: bot,
  channel: channel,
  summary: questions.first.prompt,
  detail: Questions(questions: questions),
  approvals: const [ApprovalKnown.reply],
  refusals: const [RefusalKnown.dismiss, RefusalKnown.cancelTask],
  recommended: recommended,
);

const shortOrLong = 'Uso a forma curta ou a completa?';
BotRequest plural({List<String> options = const ['Curta', 'Completa'], bool needed = true}) => wonders([
  question(shortOrLong, options: options, needed: needed),
], recommended: const Recommendation(question: 0, option: 'Curta'));

/// A form of two questions, of which the second may stay without an answer.
BotRequest labels({Recommendation? recommended}) => wonders([
  question('Quais rótulos eu uso?', header: 'Rótulos', options: ['bug', 'android', 'triagem'], multiple: true),
  question('Deixo um resumo?', header: 'Resumo', options: ['Sim', 'Não'], ownWords: false, needed: false),
], recommended: recommended);

/// Shows the conversation, and waits until its letters answer.
Future<void> openTalk(
  WidgetTester tester,
  FakeClient client, {
  Size size = phone,
  double textScale = 1,
  String at = '#/c/c1',
  TestDevice? device,
}) async {
  await showApp(tester, client: client, size: size, at: at, textScale: textScale, device: device);
  await steady(tester);
}

/// Time passes in which nothing moves: here, and at the client, which has a guard of its own.
Future<void> steady(WidgetTester tester, [FakeClient? client]) async {
  await tester.pumpAndSettle();
  await tester.pump(const Duration(milliseconds: 1100));
  client?.tick(1100);
  await tester.pumpAndSettle();
}

BuildContext _app(WidgetTester tester) => tester.element(find.byType(TalkWatch));

/// The owner goes to a conversation, or to the list.
Future<void> goTo(WidgetTester tester, String? channel) async {
  RouterScope.of(_app(tester)).go(channel == null ? FixedRoute.home : TalkRoute(ChannelId(channel)), beside: false);
  await tester.pumpAndSettle();
}

/// Whether the app would lose something of the owner's now.
bool wouldLose(WidgetTester tester) => ClientScope.of(_app(tester)).hasUnsent();

/// Taps where [says] is, the [at]th one of those there are, whatever is over it. It has to be in the window.
Future<void> press(WidgetTester tester, String says, {int at = 0}) async {
  final place = tester.getCenter(find.text(says).at(at));
  expect((Offset.zero & tester.view.physicalSize).contains(place), isTrue, reason: '$says is at $place');
  await tester.tapAt(place);
  await tester.pumpAndSettle();
}

/// What cannot be taken back: the first press only asks.
Future<void> pressTwice(WidgetTester tester, String says, {int at = 0}) async {
  await press(tester, says, at: at);
  expect(visible(tester, '$says?'), isTrue, reason: 'it asks');
  await steady(tester);
  await press(tester, '$says?', at: at);
}

final composerField = find.descendant(of: find.byType(Composer), matching: find.byType(EditableText));
String inField(WidgetTester tester) => tester.widget<EditableText>(composerField).controller.text;
bool isInField(WidgetTester tester) => tester.widget<EditableText>(composerField).focusNode.hasFocus;

TextSelection selectedInField(WidgetTester tester) => tester.widget<EditableText>(composerField).controller.selection;

/// A key of the keyboard as the platform says it to a field: the letter takes the place of what is selected.
Future<void> types(WidgetTester tester, String letter) async {
  final TextEditingValue(:text, :selection) = tester.widget<EditableText>(composerField).controller.value;
  tester.testTextInput.updateEditingValue(
    TextEditingValue(
      text: text.replaceRange(selection.start, selection.end, letter),
      selection: TextSelection.collapsed(offset: selection.start + letter.length),
    ),
  );
  await tester.pumpAndSettle();
}

/// The field of a letter: a note, or the owner's words for one of several questions.
final letterField = find
    .descendant(of: find.byType(EditableText), matching: find.byType(EditableText), matchRoot: true)
    .hitTestable();

Future<void> write(WidgetTester tester, String text, {Finder? into}) async {
  await tester.enterText(into ?? composerField, text);
  await tester.pumpAndSettle();
}

/// The key that sends: that of a phone's keyboard, or Enter of a computer's.
Future<void> send(WidgetTester tester) async {
  switch (defaultTargetPlatform) {
    case TargetPlatform.android || TargetPlatform.iOS:
      await tester.testTextInput.receiveAction(TextInputAction.send);
    default:
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
  }
  await tester.pumpAndSettle();
}

Future<void> writeAndSend(WidgetTester tester, String text) async {
  await write(tester, text);
  await send(tester);
}

/// What the owner answered, and to which requests.
List<Map<String, Object?>> answersIn(FakeClient client) => [
  for (final answer in client.commandsOf<AnswerBotRequest>()) answer.reply.toJson()..remove('approvalToken'),
];
List<String> answeredIn(FakeClient client) => [
  for (final answer in client.commandsOf<AnswerBotRequest>()) answer.requestId.value,
];
List<String> postedIn(FakeClient client) => [for (final post in client.commandsOf<PostMessage>()) post.text];

/// The service takes the last answer, and the request ends by it.
void ends(FakeClient client, RequestAnswer answer, {String id = 'ask', ClientId? by}) {
  if (by == null) client.accept(client.idOf<AnswerBotRequest>());
  resolves(
    client,
    ClientAnswer(clientId: by ?? const ClientId('client-this'), answer: answer),
    id: id,
  );
}

void resolves(FakeClient client, Resolution resolution, {String id = 'ask'}) =>
    client.event(BotRequestResolved(requestId: BotRequestId(id), channelId: talkId, resolution: resolution));

/// A request comes while the conversation is open.
Future<void> comes(WidgetTester tester, FakeClient client, BotRequest request) async {
  client.event(BotRequestOpened(request: summaryAs(request)));
  await tester.pumpAndSettle();
}

/// The service says the whole of a request that this client read.
Future<void> reads(WidgetTester tester, FakeClient client, BotRequest request) async {
  client.reply(
    client.idOf<ReadRequest>(),
    RequestRead(request: request, approvalToken: sampleTokenOf(request.requestId)),
  );
  await tester.pumpAndSettle();
}

/// The balloons of the owner, in order.
List<String> ownBalloons(WidgetTester tester) => [
  for (final balloon in tester.widgetList<OwnBalloon>(find.byType(OwnBalloon))) balloon.text,
];

/// What a message says, wherever its marks cut it.
Finder inLog(String words) => find.textContaining(words, findRichText: true).first;

String plain(String text) => text.replaceAll(RegExp('[\u2066-\u2069]'), '');

/// All the text on screen, in the order of the tree, with no marks of direction.
List<String> texts(WidgetTester tester, [Finder? within]) => [
  for (final text in tester.widgetList<RichText>(
    within == null ? find.byType(RichText) : find.descendant(of: within, matching: find.byType(RichText)),
  ))
    plain(text.text.toPlainText(includePlaceholders: false)),
];

bool saysOnScreen(WidgetTester tester, Pattern words) => texts(tester).any((text) => text.contains(words));

/// What a screen reader finds, in its order.
List<SemanticsNode> heard(WidgetTester tester) {
  final all = <SemanticsNode>[];
  void walk(SemanticsNode node) {
    all.add(node);
    for (final child in node.debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder)) {
      walk(child);
    }
  }

  walk(tester.semantics.find(find.byType(WidgetsApp)));
  return all;
}

SemanticsNode? hears(WidgetTester tester, Pattern label) =>
    heard(tester).where((node) => plain(node.label).startsWith(label)).firstOrNull;

bool isButton(SemanticsNode node) => node.flagsCollection.isButton;
bool isOff(SemanticsNode node) => node.flagsCollection.isEnabled == Tristate.isFalse;
bool? isChecked(WidgetTester tester, String option) => switch (hears(tester, option)?.flagsCollection.isChecked) {
  CheckedState.isTrue => true,
  CheckedState.isFalse => false,
  _ => null,
};
bool isOffered(WidgetTester tester, String says) {
  final button = heard(tester).where((node) => isButton(node) && plain(node.label) == says).firstOrNull;
  return button != null && !isOff(button);
}

/// The keyboard is on what says [says].
Future<void> focusOn(WidgetTester tester, String says) async {
  focusIn(tester, find.ancestor(of: find.text(says), matching: find.byType(Press)).first);
  await tester.pump();
}

/// The connection ends: what was read can be read on, and answers nothing.
Future<void> drops(WidgetTester tester, FakeClient client) async {
  client.change(
    (state) => state.copyWith(
      status: ConnectionStatus.offline,
      details: {},
      fadedDetails: {...state.fadedDetails, ...state.details},
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> key(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

/// What the faces of a bot play.
final class Watcher implements BotFaceListener {
  Watcher(WidgetTester tester, this.bot) : _all = BotReactions.of(tester.element(find.byType(Composer))) {
    _all.listen(bot, this);
  }
  final BotId bot;
  final BotReactions _all;
  final played = <FoldieReaction>[];
  bool get typing => _all.held(bot).contains(FoldieModifier.typing);

  @override
  void react(FoldieReaction reaction) => played.add(reaction);
  @override
  void changed() {}
}
