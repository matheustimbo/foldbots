import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState;

import '../../store/channels.dart';
import '../../store/groups.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/channel_faces.dart';
import '../../ui/once_after.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../ui/sign.dart';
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
  const TalkRow(this.group, this.id, {required this.first, required this.last, super.key});
  final RowGroup group;
  final HomeRowId id;

  /// Of the rows that its group shows.
  final bool first;
  final bool last;

  @override
  State<TalkRow> createState() => _TalkRowState();
}

class _TalkRowState extends State<TalkRow> with AutomaticKeepAliveClientMixin {
  late final _node = FocusNode(debugLabel: 'a row of the list')..addListener(updateKeepAlive);
  late HomeListState _list;
  bool _over = false;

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
    final (
      :channel,
      :bot,
      :request,
      :silentSince,
      isDirect: _,
      :isRemoved,
      :hasMenu,
      requests: _,
      answer: _,
      writer: _,
      owner: _,
      none: _,
    ) = read;
    final ground = selected
        ? context.fold.row(bot == null ? BotPaint.channel : paintOf(bot.look)).selected
        : _over
        ? color.hover
        : color.sheet;
    const corner = Radius.circular(Sizes.sheetRadius);
    final radius = BorderRadius.vertical(
      top: widget.first ? corner : Radius.zero,
      bottom: widget.last ? corner : Radius.zero,
    );
    final hint = TextStyles.hint.copyWith(color: widget.group == RowGroup.talks ? color.hint : color.hintStrong);
    final Widget? face = bot == null ? null : Avatar(bot, size: Sizes.rowBot);
    final row = Press(
      focusNode: _node,
      selected: selected ? true : null,
      onGround: (over) => setState(() => _over = over),
      radius: radius,
      onPress: () => _list.open(channel.channelId),
      onHold: hasMenu && bot != null
          ? () => openRowMenu(context, _list, row: _node, bot: bot, channelId: channel.channelId)
          : null,
      child: RowFrame(
        face: face == null
            ? ChannelFaces(channel.botIds, around: ground)
            : isRemoved
            ? Opacity(opacity: 0.7, child: face)
            : face,
        name: bot == null
            ? Said(ownNameOf(channel), style: TextStyles.strong, lines: 1)
            : Said.bot(
                bot,
                style: TextStyles.strong,
                beside: selected ? TextStyles.aside.copyWith(color: color.faintSelected) : null,
                lines: 1,
              ),
        hint: OnceAfter(
          since: silentSince,
          ms: silentMs,
          builder: (context, isSilent) => Said(isSilent ? t.silent.hint : _hint(read), style: hint, lines: 1),
        ),
        sign: switch (widget.group) {
          RowGroup.waiting =>
            request == null || bot?.activity == BotActivityKnown.error
                ? Sign(SignKind.stopped, onSelected: selected)
                : Sign(SignKind.question, says: read.requests > 1 ? t.home.requestCount(read.requests) : null),
          RowGroup.working => Ring(
            activityText(bot!.activity),
            inLine: faceOf(bot.activity) == FoldieState.rateLimited,
          ),
          RowGroup.talks => _talkEnd(read).sign,
        },
        under: switch (widget.group) {
          RowGroup.talks => _talkEnd(read).under,
          _ => [
            if (channel.unread > 0) _Unread(channel.unread),
            if (request?.openedAt ?? channel.lastMessage?.sentAt case final at?)
              _When(at, ago: widget.group == RowGroup.waiting),
          ],
        },
        endColor: selected ? color.faintSelected : color.faint,
      ),
    );
    // One tree for all of it: a finger that is down on the row lights it, and has to find it there when it leaves.
    final isLit = selected || _over;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: isLit ? ground : null,
        borderRadius: radius,
        // Over the line that the row before it draws at its end.
        boxShadow: !isLit || widget.first ? null : [BoxShadow(color: ground, offset: const Offset(0, -Sizes.border))],
      ),
      child: Stack(
        fit: StackFit.passthrough,
        children: [
          if (!isLit && !widget.last)
            Positioned(
              left: Sizes.rowTextStart,
              right: 12,
              bottom: 0,
              height: Sizes.border,
              child: ColoredBox(color: color.divider),
            ),
          row,
        ],
      ),
    );
  }

  /// At the end of a row of the conversations: what is new, and when.
  ({Widget? sign, List<Widget> under}) _talkEnd(_Read read) {
    final (:channel, :bot, :isRemoved) = (channel: read.channel, bot: read.bot, isRemoved: read.isRemoved);
    final unread = channel.unread;
    final sentAt = channel.lastMessage?.sentAt;
    final when = sentAt == null ? null : _When(sentAt);
    if (hasFinished(bot, channel)) return (sign: const Sign(SignKind.finished), under: [_Unread(unread), ?when]);
    if (unread > 0) return (sign: _Unread(unread), under: [?when]);
    if (isRemoved) return (sign: Text(t.removedBot.sign), under: const []);
    if (bot?.activity == BotActivityKnown.paused) {
      return (sign: Text(t.activity(BotActivityKnown.paused)), under: [?when]);
    }
    return (sign: when, under: const []);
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

/// "3 novas", and in full to a screen reader.
class _Unread extends StatelessWidget {
  const _Unread(this.count);
  final int count;

  @override
  Widget build(BuildContext context) => Text(
    t.home.newCount(count),
    semanticsLabel: t.home.unreadLabel(count),
    style: TextStyle(color: context.fold.color.text, fontWeight: FontWeight.w600),
  );
}

class _When extends StatelessWidget {
  const _When(this.at, {this.ago = false});
  final Timestamp at;
  final bool ago;

  @override
  Widget build(BuildContext context) => Now((context, now) => Text(ago ? agoTime(at, now) : shortTime(at, now)));
}

/// Where the parts of a row stand. With little room for the text, what is at its end goes under it.
class RowFrame extends StatelessWidget {
  const RowFrame({
    required this.face,
    required this.name,
    required this.hint,
    required this.sign,
    required this.under,
    this.endColor,
    super.key,
  });

  /// One as tall as any other, for the list to know the height of all of them.
  static const measure = RowFrame(
    face: null,
    name: Text('x', style: TextStyles.strong),
    hint: Text('x', style: TextStyles.hint),
    sign: Text('x'),
    under: [Text('x')],
  );

  final Widget? face;
  final Widget name;
  final Widget hint;
  final Widget? sign;
  final List<Widget> under;
  final Color? endColor;

  @override
  Widget build(BuildContext context) {
    final narrow = HomeListScope.of(context).narrow;
    final said = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        name,
        hint,
        if (narrow)
          DefaultTextStyle.merge(
            style: TextStyles.note.copyWith(color: endColor),
            child: Wrap(
              spacing: 10,
              children: [
                ?sign,
                if (under.isNotEmpty) Wrap(spacing: 8, children: under),
              ],
            ),
          ),
      ],
    );
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.row),
      child: Padding(
        padding: EdgeInsets.fromLTRB(8, narrow ? 8 : 3, 12, narrow ? 8 : 3),
        child: Row(
          children: [
            SizedBox.square(
              dimension: Sizes.rowFace,
              child: Center(child: face),
            ),
            const SizedBox(width: Sizes.rowTextStart - Sizes.rowFace - 8),
            Expanded(child: said),
            if (!narrow)
              Padding(
                padding: const EdgeInsets.only(left: 10),
                child: ConstrainedBox(
                  constraints: BoxConstraints(minHeight: MediaQuery.textScalerOf(context).scale(16) * 2.625),
                  child: DefaultTextStyle.merge(
                    style: TextStyles.note.copyWith(color: endColor),
                    maxLines: 1,
                    softWrap: false,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.end,
                      children: [
                        ?sign,
                        if (under.isNotEmpty) Row(mainAxisSize: MainAxisSize.min, spacing: 8, children: under),
                      ],
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
