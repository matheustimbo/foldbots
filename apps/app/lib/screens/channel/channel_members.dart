import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/words.dart';
import 'channel_faces.dart';
import 'part_name.dart';

/// Who can be in the channel [of], by what they do.
///
/// It keeps its last answer, so a `Select` may ask at every event.
List<BotId> _byJob(ClientState state, Channel? of) {
  final (from, last) = (_from, _last);
  if (from != null && identical(from.$1, state.bots) && identical(from.$2, state.spaces) && from.$3 == of?.spaceId) {
    return last;
  }
  final bots = [...botsFor(state, of)]
    ..sort((a, b) => _compare(calledBy(a), calledBy(b)) ?? _compare(a.name, b.name) ?? 0);
  _from = (state.bots, state.spaces, of?.spaceId);
  return _last = [for (final bot in bots) bot.botId];
}

(List<Bot>, List<Space>, SpaceId?)? _from;
var _last = const <BotId>[];

/// As in a dictionary: the accents and the case count only between two that are the same without them. Null: the same.
int? _compare(String a, String b) {
  final plain = plainName(a).compareTo(plainName(b));
  if (plain != 0) return plain;
  final exact = a.compareTo(b);
  return exact == 0 ? null : exact;
}

/// The bots there are, and which of them are in the channel.
class ChannelMembers extends StatelessWidget {
  const ChannelMembers({required this.isBusy, required this.onToggle, super.key});

  /// Whether nothing can be changed now.
  final bool Function(ClientState state) isBusy;
  final ValueChanged<BotId> onToggle;

  @override
  Widget build(BuildContext context) {
    final words = t.channelPage.members;
    final support = context.talk.support;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Select(
          (state) => state.channelDraft?.botIds.length ?? 0,
          builder: (context, n, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              PartName(
                words.title,
                aside: Text(words.count(n, channelBotsMax), style: TextStyles.situation.copyWith(color: support)),
              ),
              Semantics(
                container: true,
                liveRegion: true,
                child: n < channelBotsMax
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(22, 0, 22, 9),
                        child: Text(words.full, style: TextStyles.hint.copyWith(color: support)),
                      ),
              ),
            ],
          ),
        ),
        Semantics(
          container: true,
          explicitChildNodes: true,
          label: words.title,
          child: Select(
            (state) => _byJob(state, state.channelDraft?.of),
            same: listEquals<BotId>,
            builder: (context, bots, _) => SheetRows(
              under: 0,
              children: [
                for (final botId in bots) _Member(botId, key: ValueKey(botId), isBusy: isBusy, onToggle: onToggle),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

/// What a bot does now is not what the page is about: only that one is paused shows, for it may not answer here.
typedef _Row = ({Bot? bot, bool isIn, bool isOff, bool isBusy});

bool _same(_Row a, _Row b) =>
    a.isIn == b.isIn &&
    a.isOff == b.isOff &&
    a.isBusy == b.isBusy &&
    switch ((a.bot, b.bot)) {
      (final before?, final now?) => sameBot(before, now) && atRest(before).activity == atRest(now).activity,
      (final before, final now) => before == now,
    };

/// One bot, with its box. It reads itself from the state, so what changes of another does not rebuild it.
class _Member extends StatefulWidget {
  const _Member(this.botId, {required this.isBusy, required this.onToggle, super.key});
  final BotId botId;
  final bool Function(ClientState state) isBusy;
  final ValueChanged<BotId> onToggle;

  @override
  State<_Member> createState() => _MemberState();
}

class _MemberState extends State<_Member> {
  final _focus = FocusNode(debugLabel: 'a bot of the channel');

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  _Row _pick(ClientState state) {
    final bot = botById(state, widget.botId);
    final chosen = state.channelDraft?.botIds ?? const [];
    final isIn = chosen.contains(widget.botId);
    return (bot: bot, isIn: isIn, isOff: !isIn && chosen.length >= channelBotsMax, isBusy: widget.isBusy(state));
  }

  @override
  Widget build(BuildContext context) => Select(
    _pick,
    same: _same,
    builder: (context, row, _) {
      final (:bot, :isIn, :isOff, :isBusy) = row;
      if (bot == null) return const SizedBox.shrink();
      final talk = context.talk;
      void toggle() => widget.onToggle(widget.botId);
      // A row says a button to a screen reader, and this is a box that is checked or not.
      return ListenableBuilder(
        listenable: _focus,
        builder: (context, child) => Semantics(
          container: true,
          checked: isIn,
          enabled: !isOff && !isBusy,
          label: spokenName(bot),
          focusable: !isOff,
          focused: _focus.hasPrimaryFocus,
          onFocus: isOff ? null : _focus.requestFocus,
          onTap: isOff || isBusy ? null : toggle,
          excludeSemantics: true,
          child: child,
        ),
        child: SheetRow(
          face: Avatar.still(atRest(bot), size: Sizes.rowBot),
          focusNode: _focus,
          onPress: isOff ? null : (isBusy ? () {} : toggle),
          padding: const EdgeInsets.fromLTRB(10, 6, 12, 6),
          end: Padding(
            padding: const EdgeInsets.only(left: 6),
            child: _Box(isIn: isIn, isOff: isOff),
          ),
          child: Said.bot(bot, style: isOff ? TextStyles.body.copyWith(color: talk.support) : TextStyles.strong),
        ),
      );
    },
  );
}

class _Box extends StatelessWidget {
  const _Box({required this.isIn, required this.isOff});
  final bool isIn;
  final bool isOff;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final line = context.fold.color.line;
    return SizedBox.square(
      dimension: 24,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: isIn ? talk.strong : null,
          borderRadius: const BorderRadius.all(Radius.circular(7)),
          border: isIn ? null : Border.all(color: isOff ? line.withValues(alpha: line.a * 0.45) : line, width: 2),
        ),
        child: isIn ? Center(child: PicIcon(Pic.check, size: 16, stroke: 3.2, color: talk.strongText)) : null,
      ),
    );
  }
}
