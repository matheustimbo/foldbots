import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/moved.dart';
import '../../ui/selectable.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../channel/channel_arrived.dart';
import '../edit_bot/bot_pages.dart';
import '../edit_bot/bot_stands.dart';
import '../new_bot/first_bot.dart';
import 'at_work.dart';
import 'boxes.dart';
import 'composer.dart';
import 'facts.dart';
import 'letter.dart';
import 'log.dart';
import 'message_row.dart';
import 'open_talk.dart';
import 'talk_frame.dart';
import 'task_strip.dart';

/// Everything a conversation has, as one scroll laid out from its end. Each part reads its own piece of the state: a
/// text that a bot writes builds its own message again, and nothing else.
class TalkLogView extends StatefulWidget {
  const TalkLogView({required this.talk, super.key});
  final OpenTalk talk;

  @override
  State<TalkLogView> createState() => _TalkLogViewState();
}

/// Whose conversation it is: a bot's own, or a channel.
typedef _Kind = ({bool inChannel, BotId? own, String name});

class _TalkLogViewState extends State<TalkLogView> {
  OpenTalk get _talk => widget.talk;

  _Kind _kind(ClientState state) {
    final channel = talkIn(state, _talk.channelId);
    final bot = channel == null ? null : directBot(state, channel);
    return (
      inChannel: bot == null,
      own: bot?.botId,
      name: bot != null ? calledBy(bot) : (channel == null ? '' : channelName(state, channel)),
    );
  }

  /// One widget for each message, the same for as long as the kind is: a message that comes builds no other again.
  final _rows = <MessageId, Widget>{};
  _Kind? _rowsOf;

  Widget _row(MessageId id, _Kind kind) =>
      _rows[id] ??= _Row(key: ValueKey(id), talk: _talk, messageId: id, inChannel: kind.inChannel, own: kind.own);

  @override
  Widget build(BuildContext context) => Select(
    _kind,
    builder: (context, kind, _) {
      if (kind != _rowsOf) _rows.clear();
      _rowsOf = kind;
      return SelectableWords(
        child: KeyScroll(
          scroll: _talk.log.scroll,
          reverse: true,
          covered: () => _talk.log.covered,
          focusNode: _talk.logFocus,
          label: t.conversation.messages(kind.name),
          child: Moved(
            listens: _talk.motion.ofLines,
            away: _talk.motion.ofLog,
            veil: context.talk.background,
            child: LogRoomOf(child: _slivers(kind)),
          ),
        ),
      );
    },
  );

  Widget? _built;
  _Kind? _builtOf;
  Widget _slivers(_Kind kind) {
    if (_built != null && kind == _builtOf) return _built!;
    _builtOf = kind;
    return _built = ScrollConfiguration(
      behavior: const _NoBars(),
      child: LogView(
        log: _talk.log,
        slivers: [
          SliverToBoxAdapter(
            child: _Column(
              bottom: 14,
              child: KeyedSubtree(
                key: _talk.motion.foot,
                child: _Tail(talk: _talk, inChannel: kind.inChannel),
              ),
            ),
          ),
          Select(
            (state) => shownHistory(state, _talk.channelId)?.order,
            builder: (context, order, _) => SliverList.builder(
              itemCount: order?.length ?? 0,
              findChildIndexCallback: (key) {
                final at = order?.placeOf((key as ValueKey<MessageId>).value);
                return at == null ? null : order!.length - 1 - at;
              },
              itemBuilder: (_, at) => _row(order!.ids[order.length - 1 - at], kind),
            ),
          ),
          _Arrival(talk: _talk),
          SliverToBoxAdapter(
            child: _Column(
              top: 6,
              child: _Start(talk: _talk, inChannel: kind.inChannel),
            ),
          ),
        ],
      ),
    );
  }
}

/// A finger, a wheel or the keys scroll it, as in the React app: it draws no bar.
class _NoBars extends ScrollBehavior {
  const _NoBars();
  @override
  Widget buildScrollbar(BuildContext context, Widget child, ScrollableDetails details) => child;
  @override
  Widget buildOverscrollIndicator(BuildContext context, Widget child, ScrollableDetails details) => child;
}

/// The column of the conversation, as wide as it may be.
class _Column extends StatelessWidget {
  const _Column({required this.child, this.top = 0, this.bottom = 0});
  final double top;
  final double bottom;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.fromLTRB(columnMargin(context), top, columnMargin(context), bottom),
    child: Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: Sizes.column),
        child: SizedBox(width: double.infinity, child: child),
      ),
    ),
  );
}

/// Things one under the other, each with the gap over it.
class _Gapped extends StatelessWidget {
  const _Gapped(this.children);
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final child in children)
        Padding(
          key: child.key == null ? null : ValueKey(child.key),
          padding: const EdgeInsets.only(top: Sizes.talkGap),
          child: child,
        ),
    ],
  );
}

typedef _RowView = ({Message? message, bool newDay, Writer? writer, List<EndedLine> ended, List<Task> tasks});

/// One message, with the day over it when it is the first of one, and the requests that ended after it.
class _Row extends StatelessWidget {
  const _Row({required this.talk, required this.messageId, required this.inChannel, required this.own, super.key});
  final OpenTalk talk;
  final MessageId messageId;
  final bool inChannel;
  final BotId? own;

  _RowView _pick(ClientState state) {
    final history = shownHistory(state, talk.channelId);
    final at = history?.order.placeOf(messageId);
    if (history == null || at == null) {
      return (message: null, newDay: false, writer: null, ended: const [], tasks: const []);
    }
    final message = history.messages[at];
    return (
      message: message,
      newDay: at == 0 || !sameDay(history.messages[at - 1].sentAt, message.sentAt),
      writer: writerOf(state, message),
      ended: talk.ended(state)[messageId] ?? const [],
      tasks: talk.taskEnds(state)[messageId] ?? const [],
    );
  }

  bool _same(_RowView a, _RowView b) =>
      identical(a.message, b.message) &&
      a.newDay == b.newDay &&
      (a.writer == null || b.writer == null
          ? a.writer == b.writer
          : sameWriter(a.writer!, b.writer!, withFace: inChannel)) &&
      listEquals(a.ended, b.ended) &&
      listEquals(a.tasks, b.tasks);

  @override
  Widget build(BuildContext context) => Select(
    _pick,
    same: _same,
    builder: (context, row, _) {
      final (:message, :newDay, :writer, :ended, :tasks) = row;
      if (message == null) return const SizedBox.shrink();
      return LogRow(
        log: talk.log,
        messageId: messageId,
        isWhole: message.state != MessageStateKnown.writing,
        child: _Column(
          child: _Gapped([
            if (newDay) _Day(message.sentAt),
            MessageView(
              key: const ValueKey('message'),
              writer: writer!,
              message: message,
              inChannel: inChannel,
              own: own,
            ),
            for (final line in ended)
              EndedLetter(key: ValueKey(line.request.requestId), talk: talk, ended: line, inChannel: inChannel),
            for (final task in tasks) TaskEnd(task, onAskWhy: talk.suggest, key: ValueKey(task.taskId)),
          ]),
        ),
      );
    },
  );
}

class _Day extends StatelessWidget {
  const _Day(this.at);
  final Timestamp at;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    child: Now(
      (context, now) => Text(
        dayLabel(at, now),
        textAlign: TextAlign.center,
        style: TextStyles.note.copyWith(color: context.talk.dates),
      ),
    ),
  );
}

class _Note extends StatelessWidget {
  const _Note(this.text, {this.isTrouble = false, this.isLive = false});
  final String text;
  final bool isTrouble;
  final bool isLive;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: isLive,
    child: Text(
      text,
      textAlign: TextAlign.center,
      style: TextStyles.hint.copyWith(color: isTrouble ? context.fold.color.stoppedTalk : context.talk.support),
    ),
  );
}

/// Over the first message: that they are on their way, or did not come, or that there are more; and the requests that
/// ended before all of them.
class _Start extends StatelessWidget {
  const _Start({required this.talk, required this.inChannel});
  final OpenTalk talk;
  final bool inChannel;

  @override
  Widget build(BuildContext context) => Select(
    (state) {
      final history = shownHistory(state, talk.channelId);
      return (
        refusal: state.pageRefusals[talk.channelId],
        isRead: history != null,
        hasOlder: history?.hasOlder ?? false,
        ended: talk.ended(state)[null] ?? const <EndedLine>[],
        tasks: talk.taskEnds(state)[null] ?? const <Task>[],
      );
    },
    same: (a, b) =>
        a.refusal == b.refusal &&
        a.isRead == b.isRead &&
        a.hasOlder == b.hasOlder &&
        listEquals(a.ended, b.ended) &&
        listEquals(a.tasks, b.tasks),
    builder: (context, start, _) {
      Widget link(String says) => SelectionContainer.disabled(
        child: WordsLink(
          says,
          style: TextStyles.hint.copyWith(color: context.talk.support),
          onPress: () => talk.client.readOlder(talk.channelId),
        ),
      );
      return _Gapped([
        if (start.refusal case final refusal?)
          Wrap(
            alignment: WrapAlignment.center,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 12,
            runSpacing: 4,
            children: [
              _Note(t.conversation.notRead(whyNot(refusal)), isTrouble: true, isLive: true),
              link(t.conversation.retry),
            ],
          )
        else if (!start.isRead)
          _Note(t.conversation.loading, isLive: true)
        else if (start.hasOlder)
          Center(heightFactor: 1, child: link(t.conversation.older)),
        for (final line in start.ended)
          EndedLetter(key: ValueKey(line.request.requestId), talk: talk, ended: line, inChannel: inChannel),
        for (final task in start.tasks) TaskEnd(task, onAskWhy: talk.suggest, key: ValueKey(task.taskId)),
      ]);
    },
  );
}

/// A conversation with nothing in it yet.
class _Arrival extends StatelessWidget {
  const _Arrival({required this.talk});
  final OpenTalk talk;

  bool _isEmpty(ClientState state) {
    final history = shownHistory(state, talk.channelId);
    return history != null &&
        history.messages.isEmpty &&
        !state.requests.any((request) => request.channelId == talk.channelId) &&
        !state.outgoing.any((text) => text.channelId == talk.channelId) &&
        talk.ended(state).isEmpty &&
        talk.taskEnds(state).isEmpty;
  }

  @override
  Widget build(BuildContext context) => Select(
    (state) {
      if (!_isEmpty(state)) return null;
      final channel = talkIn(state, talk.channelId);
      if (channel == null) return null;
      final bot = directBot(state, channel);
      return (
        bot: removedIn(state, talk.channelId) == null && canMakeBots(state) ? bot : null,
        channel: bot == null && channel.name != null && channel.botIds.isNotEmpty && canMakeChannels(state)
            ? channel
            : null,
        isFirst: isFirstBot(state, bot),
      );
    },
    builder: (context, arrived, _) {
      if (arrived == null) return const SliverToBoxAdapter();
      final (:bot, :channel, :isFirst) = arrived;
      return ListenableBuilder(
        listenable: talk.draft,
        builder: (context, _) {
          final arrived = channel != null
              ? ChannelArrived(channel)
              : bot == null
              ? null
              : Arrived(
                  bot: bot,
                  first: isFirst,
                  folder: BotPages.of(context).arrived[bot.botId],
                  text: talk.draft.text,
                  onTake: (request) {
                    talk.draft.write(request);
                    talk.field.requestFocus();
                  },
                );
          if (arrived != null) return _centred(arrived);
          return SliverToBoxAdapter(child: _Column(child: _Gapped([_Note(t.conversation.empty)])));
        },
      );
    },
  );

  /// In the middle of what is not covered, or as tall as it is.
  static Widget _centred(Widget child) => SliverToBoxAdapter(
    child: Builder(
      builder: (context) => ConstrainedBox(
        constraints: BoxConstraints(minHeight: max(0, LogRoom.heightOf(context) - _around)),
        child: _Column(child: Center(child: child)),
      ),
    ),
  );

  /// The room over it and under it in the log.
  static const _around = 20.0;
}

typedef _TailView = ({
  bool isSpaceFull,
  List<OutgoingText> outgoing,
  bool isWaited,
  Bot? lost,
  FolderPath? folder,
  bool isStopped,
  Bot? bot,
  bool isRemoved,
  List<RequestSummary> requests,
  Bot? atWork,
  Timestamp? asked,
});

/// Under the last message: what is on its way, what the bot's state asks of the owner, and the requests, which stay at
/// the end, with the owner's answer, until the service says that they ended.
class _Tail extends StatelessWidget {
  const _Tail({required this.talk, required this.inChannel});
  final OpenTalk talk;
  final bool inChannel;

  _TailView _pick(ClientState state) {
    final bot = botOf(state, talk.channelId);
    final history = shownHistory(state, talk.channelId);
    final outgoing = outgoingTexts(state, talk.channelId);
    final requests = requestsIn(state, talk.channelId);
    final lost = bot != null && isWithoutFolder(bot);
    final removed = removedIn(state, talk.channelId) != null;
    final messages = history?.messages;
    final said = messages != null && messages.isNotEmpty;
    final atWork =
        !removed &&
            history != null &&
            (said || outgoing.isNotEmpty) &&
            bot != null &&
            showsAtWork(state, bot, said ? messages[messages.length - 1] : null)
        ? bot
        : null;
    // What the bot works on: the last thing said to it, by the owner or by a routine.
    Timestamp? asked;
    for (var at = (atWork == null || messages == null ? 0 : messages.length) - 1; at >= 0; at--) {
      if (messages![at].author is BotAuthor) continue;
      asked = messages[at].sentAt;
      break;
    }
    return (
      isSpaceFull: state.spaceFull == true,
      outgoing: outgoing,
      isWaited:
          history != null && !history.hasOlder && isFirstBot(state, bot) && isFirstRequest(state, history, outgoing),
      lost: lost && history != null ? bot : null,
      folder: lost ? state.settings[bot.botId]?.settings?.folder : null,
      isStopped: bot?.activity == BotActivityKnown.error && !lost && requests.isEmpty && history != null,
      bot: bot,
      isRemoved: removed,
      requests: requests,
      atWork: atWork,
      asked: asked,
    );
  }

  static bool _same(_TailView a, _TailView b) =>
      a.isSpaceFull == b.isSpaceFull &&
      listEquals(a.outgoing, b.outgoing) &&
      a.isWaited == b.isWaited &&
      identical(a.lost, b.lost) &&
      a.folder == b.folder &&
      a.isStopped == b.isStopped &&
      a.bot?.botId == b.bot?.botId &&
      a.isRemoved == b.isRemoved &&
      identical(a.atWork, b.atWork) &&
      a.asked == b.asked &&
      listEquals(a.requests, b.requests);

  @override
  Widget build(BuildContext context) => Select(
    _pick,
    same: _same,
    builder: (context, tail, _) => ListenableBuilder(
      listenable: Listenable.merge([talk.opened, talk.isSilent]),
      builder: (context, _) => _Gapped([
        // In the conversation, over what the owner may press: there it takes no room from the log.
        if (tail.isSpaceFull) ComposerNote(t.app.spaceFull),
        for (final text in tail.outgoing) OutgoingMessage(text, mayRetry: !tail.isRemoved, key: ValueKey(text.id)),
        if (tail.isWaited && !talk.isSilent.value)
          Padding(
            padding: const EdgeInsets.only(top: 14, bottom: 6),
            child: Center(
              heightFactor: 1,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 340),
                child: _Note(t.newBot.arrived.canLeave),
              ),
            ),
          ),
        if (tail.atWork case final bot?) AtWork(bot, since: tail.asked),
        if (tail.lost case final bot?) _noFolder(context, bot, tail.folder),
        if (tail.isStopped) const StoppedLetter(),
        if (tail.bot case final bot? when talk.isSilent.value) Silent(bot),
        for (final request in tail.requests)
          Moved(
            key: ValueKey(request.requestId),
            listens: talk.motion.opens,
            away: talk.motion.ofAsk,
            veil: context.talk.background,
            child: talk.opened.value.contains(request.requestId)
                ? Letter(talk: talk, request: request, inChannel: inChannel)
                : ClosedLetter(talk: talk, request: request, inChannel: inChannel),
          ),
      ]),
    ),
  );

  Widget _noFolder(BuildContext context, Bot bot, FolderPath? folder) {
    final state = talk.state;
    return NoFolder(
      bot: bot,
      path: folder,
      onChoose: mayMove(state, bot)
          ? () => openBotEdit(context, bot.botId, back: talk.channelId, fold: EditFold.folder)
          : null,
    );
  }
}
