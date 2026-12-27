import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState;

import '../../shell/layout.dart';
import '../../store/channels.dart';
import '../../store/groups.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/carry.dart';
import '../../ui/channel_faces.dart';
import '../../ui/moved.dart';
import '../../ui/once_after.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'home_list.dart';
import 'row_menu.dart';
import 'row_words.dart';

/// What a row reads of the state. While it is equal, the row is not built again.
typedef _Read = ({
  Channel channel,

  /// Null for a channel: it shows its bots.
  Bot? bot,

  /// The conversation is the bot's own.
  bool isDirect,
  bool isRemoved,
  bool hasMenu,

  /// The oldest of what the bot asks here, and how many there are.
  RequestSummary? request,
  int requests,
  Answer? answer,

  /// Who wrote the last message, in a channel.
  Bot? writer,
  PersonId? owner,

  /// What stands where there is no message yet.
  String none,
  int? silentSince,
});

_Read? _read(ClientState state, RowGroup group, HomeRowId id) {
  final (:channelId, :botId) = id;
  final channel = talkIn(state, channelId);
  if (channel == null) return null;
  final bot = botId == null ? null : writerIn(state, botId);
  final own = directBot(state, channel);
  RequestSummary? first;
  var requests = 0;
  if (group == RowGroup.waiting) {
    for (final request in state.requests) {
      if (request.channelId != channelId || request.botId != botId) continue;
      first ??= request;
      requests++;
    }
  }
  final author = channel.lastMessage?.author;
  return (
    channel: channel,
    bot: bot,
    isDirect: own != null,
    isRemoved: removedIn(state, channelId) != null,
    hasMenu: hasMenu(state, channel),
    request: first,
    requests: requests,
    answer: first == null ? null : state.answers[first.requestId],
    writer: own == null && author is BotAuthor ? writerIn(state, author.botId) : null,
    owner: state.owner,
    none: own != null ? (canMakeBots(state) ? t.home.ready : '') : (canMakeChannels(state) ? t.conversation.empty : ''),
    silentSince: group == RowGroup.talks && bot != null ? silentSince(state, bot, channelId) : null,
  );
}

/// One conversation in the list. It is a sign only: what a bot asks is answered in its conversation. It reads itself
/// from the state, so an event of another one does not build it again.
class TalkRow extends StatefulWidget {
  const TalkRow(this.group, this.id, {super.key});
  final RowGroup group;
  final HomeRowId id;

  @override
  State<TalkRow> createState() => _TalkRowState();
}

class _TalkRowState extends State<TalkRow> with AutomaticKeepAliveClientMixin {
  late final _node = FocusNode(debugLabel: 'a row of the list')..addListener(updateKeepAlive);
  late HomeListState _list;

  /// A row with the focus keeps it when it is scrolled away.
  @override
  bool get wantKeepAlive => _node.hasFocus;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _list = HomeListScope.of(context).list..rowIsThere(widget.id, _node);
  }

  @override
  void deactivate() {
    _list.rowIsGone(widget.id, _node);
    super.deactivate();
  }

  @override
  void activate() {
    super.activate();
    _list.rowIsThere(widget.id, _node);
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return Select(
      (state) => _read(state, widget.group, widget.id),
      builder: (context, read, _) => read == null
          ? const SizedBox.shrink()
          : ValueListenableBuilder(
              valueListenable: _list.openBeside,
              builder: (context, open, _) => _row(context, read, selected: open == widget.id.channelId),
            ),
    );
  }

  Widget _row(BuildContext context, _Read read, {required bool selected}) {
    final color = context.fold.color;
    final (channel, bot, request, silentSince) = (read.channel, read.bot, read.request, read.silentSince);
    final (isRemoved, hasMenu) = (read.isRemoved, read.hasMenu);
    final waits = widget.group == RowGroup.waiting;
    final face = bot == null
        ? null
        : CarryPoint(
            id: bot.botId.value,
            place: FacePlace.row,
            child: Moved(
              listens: _list.moves,
              away: _list.moves.ofFace(channel.channelId),
              child: Avatar(bot, size: Sizes.rowBot),
            ),
          );
    final aside = TextStyles.aside.copyWith(color: selected ? color.faintSelected : color.hint);
    final strong = TextStyles.strong.copyWith(color: color.text);
    final sentAt = request?.openedAt ?? channel.lastMessage?.sentAt;
    final hasDot = waits || channel.unread > 0;
    return Moved(
      listens: _list.moves,
      away: _list.moves.ofRow(widget.id),
      veil: color.listBackground,
      child: Press(
        focusNode: _node,
        selected: selected ? true : null,
        color: selected ? color.wash : null,
        hoverColor: color.wash,
        radius: const BorderRadius.all(Radius.circular(Sizes.rowRadius)),
        onPress: () => _list.open(channel.channelId, from: context),
        onHold: hasMenu && bot != null
            ? () => openRowMenu(context, _list, row: _node, bot: bot, channelId: channel.channelId)
            : null,
        child: RowFrame(
          face: face == null
              ? ChannelFaces(channel.botIds, around: selected ? color.sheet : color.listBackground)
              : isRemoved
              ? Opacity(opacity: 0.7, child: face)
              : face,
          name: bot == null
              ? Said(ownNameOf(channel), style: strong, lines: 1)
              : Said.bot(bot, style: strong, beside: aside, lines: 1),
          hint: OnceAfter(
            since: silentSince,
            ms: silentMs,
            builder: (context, isSilent) => Said(
              isSilent ? t.silent.hint : _hint(read),
              style: TextStyles.hint.copyWith(color: waits ? color.hintStrong : color.hint),
              lines: 1,
            ),
          ),
          when: sentAt == null && !hasDot ? null : _When(sentAt, ago: waits, dot: hasDot ? _dotSays(read) : null),
          sign: _sign(read, selected: selected),
          endColor: selected ? color.faintSelected : color.hint,
        ),
      ),
    );
  }

  /// What the dot before the time says aloud.
  static String _dotSays(_Read read) => [
    if (read.request != null && read.requests < 2) t.home.question,
    if (read.channel.unread > 0) t.home.unreadLabel(read.channel.unread),
  ].join(', ');

  /// At the end of the second line, in a word: what the group of the row does not say by itself.
  Widget? _sign(_Read read, {required bool selected}) {
    final (channel, bot, request) = (read.channel, read.bot, read.request);
    final color = context.fold.color;
    final unread = channel.unread;
    final news = unread > 0
        ? Text(
            t.home.newCount(unread),
            semanticsLabel: '',
            style: TextStyle(color: color.text),
          )
        : null;
    switch (widget.group) {
      case RowGroup.waiting:
        if (request == null || bot?.activity == BotActivityKnown.error) {
          return Text(t.home.stopped, style: TextStyle(color: selected ? color.stoppedTalk : color.stopped));
        }
        return read.requests > 1 ? Text(t.home.requestCount(read.requests)) : news;
      case RowGroup.working:
        // That it works the group says, and its face how. A bot that stands in line does not work.
        final says = activityText(bot!.activity);
        return faceOf(bot.activity) == FoldieState.rateLimited
            ? Text(says)
            : news ?? Semantics(label: says, child: const SizedBox.shrink());
      case RowGroup.talks:
        if (hasFinished(bot, channel)) return Text(t.home.finished, style: TextStyle(color: color.finished));
        if (news != null) return news;
        if (read.isRemoved) return Text(t.removedBot.sign);
        return bot?.activity == BotActivityKnown.paused ? Text(t.activity(BotActivityKnown.paused)) : null;
    }
  }

  static String _hint(_Read read) {
    final (:channel, :bot, :request, :answer) = (
      channel: read.channel,
      bot: read.bot,
      request: read.request,
      answer: read.answer,
    );
    if (request != null) {
      if (answer != null) {
        return switch (answer.status) {
          Failed(:final reason) => t.request.notAnswered(whyNot(reason)),
          Sending() => t.request.sending,
          _ => t.request.accepted,
        };
      }
      final asks = inFull(request.summary.value);
      return read.isDirect ? asks : t.home.inChannel(ownNameOf(channel), asks);
    }
    if (bot != null && isWithoutFolder(bot)) return t.noFolder.hint;
    return lastWords(channel.lastMessage, owner: read.owner, writer: read.writer, none: read.none);
  }
}

/// When, after a dot for what is new or waits. [dot] is what that says aloud.
class _When extends StatelessWidget {
  const _When(this.at, {required this.ago, required this.dot});
  final Timestamp? at;
  final bool ago;
  final String? dot;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 6,
    children: [
      if (dot case final says?)
        Semantics(
          label: says,
          child: DecoratedBox(
            decoration: BoxDecoration(color: context.fold.color.brand, shape: BoxShape.circle),
            child: const SizedBox.square(dimension: Sizes.unreadDot),
          ),
        ),
      if (at case final at?) Now((context, now) => Text(ago ? agoTime(at, now) : shortTime(at, now))),
    ],
  );
}

/// Where the parts of a row stand. With little room for the text, what is at its end goes under it.
class RowFrame extends StatelessWidget {
  const RowFrame({
    required this.face,
    required this.name,
    required this.hint,
    required this.when,
    required this.sign,
    this.endColor,
    super.key,
  });

  /// One as tall as any other, for the list to know the height of all of them.
  static const measure = RowFrame(
    face: null,
    name: Text('x', style: TextStyles.strong),
    hint: Text('x', style: TextStyles.hint),
    when: Text('x'),
    sign: Text('x'),
  );

  final Widget? face;
  final Widget name;
  final Widget hint;

  /// At the end of the first line, and of the second.
  final Widget? when;
  final Widget? sign;
  final Color? endColor;

  @override
  Widget build(BuildContext context) {
    final narrow = HomeListScope.of(context).narrow;
    Widget line(Widget says, Widget? end) => Row(
      crossAxisAlignment: CrossAxisAlignment.baseline,
      textBaseline: TextBaseline.alphabetic,
      spacing: 8,
      children: [
        Expanded(child: says),
        ?end,
      ],
    );
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.row),
      child: Padding(
        padding: const EdgeInsets.all(5),
        child: Row(
          spacing: context.shellWidth.placesAside ? 8 : 11,
          children: [
            SizedBox.square(
              dimension: Sizes.rowFace,
              child: Center(child: face),
            ),
            Expanded(
              child: DefaultTextStyle.merge(
                style: TextStyles.clock.copyWith(color: endColor),
                maxLines: 1,
                softWrap: false,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (narrow) ...[
                      name,
                      hint,
                      Wrap(spacing: 10, children: [?when, ?sign]),
                    ] else ...[
                      line(name, when),
                      line(hint, sign),
                    ],
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
