import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/avatar.dart';
import '../../ui/channel_faces.dart';
import '../../ui/confirm.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/time.dart' as time show waitsSince;
import '../../words/words.dart';
import 'open_talk.dart';
import 'seams.dart';

typedef _Top = ({Channel channel, Bot? bot, String name, RemovedBot? removed, Timestamp? waitsSince, bool canEdit});

/// Who the owner talks to, and what they do now. Over it, for a moment, why a press did nothing.
class TalkHeader extends StatelessWidget {
  const TalkHeader({required this.talk, required this.pencil, super.key});
  final OpenTalk talk;
  final FocusNode pencil;

  _Top? _pick(ClientState state) {
    final channel = talkIn(state, talk.channelId);
    if (channel == null) return null;
    final bot = directBot(state, channel);
    final removed = removedIn(state, talk.channelId);
    return (
      channel: channel,
      bot: bot,
      name: channelName(state, channel),
      removed: removed,
      waitsSince: state.requests.where((request) => request.channelId == talk.channelId).firstOrNull?.openedAt,
      canEdit: bot != null && removed == null && hasEditPage(state, bot),
    );
  }

  static bool _same(_Top? a, _Top? b) => a == null || b == null
      ? a == b
      : identical(a.bot, b.bot) &&
            a.name == b.name &&
            _sameBots(a.channel.botIds, b.channel.botIds) &&
            identical(a.removed, b.removed) &&
            a.waitsSince == b.waitsSince &&
            a.canEdit == b.canEdit;

  static bool _sameBots(List<BotId> a, List<BotId> b) =>
      a.length == b.length && Iterable<int>.generate(a.length).every((at) => a[at] == b[at]);

  @override
  Widget build(BuildContext context) => Select(
    _pick,
    same: _same,
    builder: (context, top, _) => top == null ? const SizedBox.shrink() : _look(context, top),
  );

  Widget _look(BuildContext context, _Top top) {
    final (:channel, :bot, :name, :removed, :waitsSince, :canEdit) = top;
    final color = context.fold.color;
    final colors = context.talk;
    final beside = context.shellWidth.beside;
    final safe = MediaQuery.paddingOf(context);
    final title = TextStyles.title.copyWith(color: color.text);
    final hasFace = !canEdit || MediaQuery.widthOf(context) >= 260;
    return Stack(
      children: [
        DecoratedBox(
          decoration: BoxDecoration(
            color: colors.top,
            border: Border(
              bottom: BorderSide(color: color.border, width: Sizes.border),
            ),
          ),
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: (beside ? Sizes.talkTopWide : Sizes.talkTop) + safe.top),
            child: Padding(
              padding: EdgeInsets.fromLTRB(beside ? 16 : 2, 4 + safe.top, beside && canEdit ? 2 : 12, 4),
              child: Row(
                children: [
                  if (!beside)
                    IconButtonOf(
                      Pic.arrowLeft,
                      label: t.conversation.back,
                      onPress: RouterScope.of(context).up,
                      size: 23,
                    ),
                  if (hasFace)
                    Padding(
                      padding: const EdgeInsets.only(right: 9),
                      child: SizedBox.square(
                        dimension: Sizes.rowFace,
                        child: bot == null
                            ? ChannelFaces(channel.botIds, around: colors.top)
                            : Center(child: Avatar(bot, size: Sizes.talkBot)),
                      ),
                    ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Focus(
                          focusNode: talk.title,
                          child: Semantics(
                            container: true,
                            header: true,
                            child: bot == null
                                ? Said(name, style: title, lines: 1)
                                : Said.bot(
                                    bot,
                                    style: title,
                                    lines: 1,
                                    beside: TextStyles.hint.copyWith(color: colors.support),
                                  ),
                          ),
                        ),
                        _Under(
                          noticed: !beside,
                          child: Semantics(
                            container: true,
                            child: _Situation(channel: channel, bot: bot, removed: removed, waitsSince: waitsSince),
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (canEdit)
                    IconButtonOf(
                      Pic.pencil,
                      label: t.editBot.open(spokenName(bot!)),
                      focusNode: pencil,
                      size: 21,
                      stroke: 1.9,
                      width: 46,
                      onPress: () => TalkSeams.editBot(context, bot.botId, back: talk.channelId),
                    ),
                ],
              ),
            ),
          ),
        ),
        // Over the header and not beside it: it must move nothing, and hide nothing of a request.
        Positioned.fill(child: _Refused(talk)),
        Positioned(
          left: 0,
          top: 0,
          child: ValueListenableBuilder(valueListenable: talk.announcer, builder: (_, says, _) => Aloud(says)),
        ),
      ],
    );
  }
}

class _Refused extends StatelessWidget {
  const _Refused(this.talk);
  final OpenTalk talk;

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: ValueListenableBuilder(
      valueListenable: talk.refused,
      builder: (context, why, _) => Stack(
        children: [
          Aloud(why),
          if (why != null)
            Positioned.fill(
              child: ExcludeSemantics(
                child: ColoredBox(
                  color: context.talk.top,
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(16, MediaQuery.paddingOf(context).top, 16, 0),
                    child: Center(
                      child: Text(
                        why,
                        textAlign: TextAlign.center,
                        style: TextStyles.hintStrong.copyWith(color: context.fold.color.text),
                      ),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    ),
  );
}

/// What the bot does now, or since when it waits for the owner; of a channel, how many are in it.
class _Situation extends StatelessWidget {
  const _Situation({required this.channel, required this.bot, required this.removed, required this.waitsSince});
  final Channel channel;
  final Bot? bot;
  final RemovedBot? removed;
  final Timestamp? waitsSince;

  @override
  Widget build(BuildContext context) {
    final quiet = TextStyles.situation.copyWith(color: context.talk.support);
    final (bot, removed, since) = (this.bot, this.removed, waitsSince);
    if (removed != null) return Now((_, now) => Text(t.removedBot.on(onDay(removed.removedAt, now)), style: quiet));
    if (bot == null) return Text(t.channel.members(channel.botIds.length), style: quiet);
    final stopped = bot.activity == BotActivityKnown.error;
    if (!stopped && since != null) return Now((_, now) => Text(time.waitsSince(since, now), style: quiet));
    return Text(situationText(bot), style: stopped ? quiet.copyWith(color: context.fold.color.stoppedTalk) : quiet);
  }
}

/// The connection's notice comes and goes in the room of the line under the name, and moves nothing. Beside the list,
/// the list has it.
///
/// STAND-IN: `ConnectionBanner` has a sheet of its own.
class _Under extends StatelessWidget {
  const _Under({required this.noticed, required this.child});
  final bool noticed;
  final Widget child;

  @override
  Widget build(BuildContext context) => !noticed
      ? child
      : Select(
          (state) => (state.status, state.closed),
          child: child,
          builder: (context, connection, child) {
            final (status, closed) = connection;
            if (status == ConnectionStatus.live) return child!;
            final style = TextStyles.situation.copyWith(color: context.talk.support);
            final outdated = status == ConnectionStatus.outdated;
            final says = Semantics(
              container: true,
              liveRegion: true,
              child: Text(outdated ? t.app.outdated : closedText(closed) ?? t.app.reconnecting, style: style),
            );
            final reload = ThisDevice.of(context).reload;
            if (!outdated || reload == null) return says;
            return Wrap(
              spacing: 12,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                says,
                Confirm.link(
                  of: 'page',
                  says: t.app.reload,
                  does: t.confirm.reloadDoes,
                  loses: ClientScope.of(context).hasUnsent,
                  onConfirm: reload,
                  style: style,
                ),
              ],
            );
          },
        );
}
