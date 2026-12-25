import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/avatar.dart';
import '../../ui/carry.dart';
import '../../ui/channel_faces.dart';
import '../../ui/glass.dart';
import '../../ui/icon.dart';
import '../../ui/menu.dart';
import '../../ui/menu_row.dart';
import '../../ui/moved.dart';
import '../../ui/notice.dart';
import '../../ui/page_frame.dart';
import '../../ui/press.dart';
import '../../ui/round_button.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/time.dart' as time show waitsSince;
import '../../words/words.dart';
import '../edit_bot/bot_pages.dart';
import 'open_talk.dart';

typedef _Top = ({Channel channel, Bot? bot, String name, RemovedBot? removed, Timestamp? waitsSince, bool canEdit});

/// Between the buttons of the header and what is in its middle.
const _beside = Sizes.headSide + Sizes.touch + 4;

/// Who the owner talks to, over the conversation: the face, and a tag with the job and the name, which open the profile;
/// and the buttons at its sides. Under them, on a phone, what the app says of the connection and of the space. For a
/// moment, it says why a press did nothing.
class TalkHeader extends StatelessWidget {
  const TalkHeader({
    required this.talk,
    required this.actions,
    required this.onProfile,
    required this.strip,
    super.key,
  });
  final OpenTalk talk;

  /// Of the button with the actions.
  final FocusNode actions;

  /// Null: who it is stands beside the conversation already.
  final VoidCallback? onProfile;

  /// On a phone, what the list says elsewhere.
  final Widget? strip;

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
    final beside = context.shellWidth.beside;
    final safe = MediaQuery.paddingOf(context);
    final said = bot == null ? name : spokenName(bot);
    final (profile, edit) = (onProfile, canEdit ? bot : null);
    final under = beside ? 8.0 : 0.0;
    // The tag is over the foot of the face.
    final who = Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Align(
          heightFactor: (Sizes.talkBot - 3) / Sizes.talkBot,
          alignment: Alignment.topCenter,
          child: SizedBox.square(
            dimension: Sizes.talkBot,
            child: bot == null
                ? Center(child: ChannelFaces(channel.botIds, around: context.talk.top))
                : CarryPoint(
                    id: bot.botId.value,
                    place: FacePlace.head,
                    child: Avatar(bot, size: Sizes.talkBot),
                  ),
          ),
        ),
        Drawing(
          listens: talk.motion.opens,
          as: talk.motion.ofTag,
          child: Glass(
            radius: const BorderRadius.all(Radius.circular(Sizes.tagRadius)),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: 4,
                children: [
                  Flexible(
                    child: bot == null
                        ? Said(name, style: TextStyles.tag.copyWith(color: color.text), lines: 1)
                        : Said.bot(
                            bot,
                            style: TextStyles.tag.copyWith(color: color.text),
                            beside: TextStyles.aside.copyWith(color: context.talk.support),
                            lines: 1,
                          ),
                  ),
                  if (profile != null) PicIcon(Pic.chevronRight, size: 12, color: context.talk.support),
                ],
              ),
            ),
          ),
        ),
      ],
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Stack(
          children: [
            ConstrainedBox(
              constraints: BoxConstraints(minHeight: safe.top + (beside ? Sizes.talkStartWide : Sizes.talkStart)),
              child: Padding(
                padding: EdgeInsets.fromLTRB(_beside, safe.top + 7 + under, _beside, 19),
                child: Center(
                  heightFactor: 1,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 320),
                    child: Focus(
                      focusNode: talk.title,
                      child: Semantics(
                        container: true,
                        explicitChildNodes: true,
                        header: true,
                        label: said,
                        child: profile == null
                            ? ExcludeSemantics(child: who)
                            : Press(
                                label: t.bot.details(said),
                                onPress: profile,
                                radius: const BorderRadius.all(Radius.circular(Sizes.tagRadius)),
                                child: who,
                              ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
            // What it does is on its face and in its profile. Who does not see the face hears it here.
            Positioned(
              top: safe.top,
              left: _beside,
              child: _Situation(channel: channel, bot: bot, removed: removed, waitsSince: waitsSince),
            ),
            if (!beside)
              Positioned(
                left: Sizes.headSide,
                top: safe.top + Sizes.headTop,
                child: BackArrow.round(label: t.conversation.back, onPress: RouterScope.of(context).up),
              ),
            if (profile != null || edit != null)
              Positioned(
                right: Sizes.headSide,
                top: safe.top + Sizes.headTop + under,
                child: RoundButton(
                  Pic.more,
                  label: t.places.actions,
                  focusNode: actions,
                  onPress: () => _openActions(context, said, profile, edit),
                ),
              ),
            // Over the header and not beside it: it must move nothing, and hide nothing of a request.
            Positioned(left: Sizes.headSide, right: Sizes.headSide, top: safe.top + 6, child: _Refused(talk)),
            Positioned(
              left: 0,
              top: 0,
              child: ValueListenableBuilder(valueListenable: talk.announcer, builder: (_, says, _) => Aloud(says)),
            ),
          ],
        ),
        if (!beside) const _Connection(),
        ?strip,
      ],
    );
  }

  void _openActions(BuildContext context, String said, VoidCallback? profile, Bot? edit) {
    final menu = MenuLayer.of(context);
    menu.open(
      opener: actions,
      label: t.places.actions,
      rows: (_) => SheetRows.bare(
        children: [
          if (profile != null)
            MenuRow(
              icon: Pic.bot,
              name: t.bot.details(said),
              onPress: () {
                menu.close();
                profile();
              },
            ),
          if (edit != null)
            MenuRow(
              icon: Pic.pencil,
              name: t.editBot.open(said),
              onPress: () {
                menu.leave();
                openBotEdit(context, edit.botId, back: talk.channelId);
              },
            ),
        ],
      ),
    );
  }
}

/// Words of the app that float over the conversation. While they are there nothing is read through them.
class _Pill extends StatelessWidget {
  const _Pill({required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => Center(
    heightFactor: 1,
    child: Glass(
      radius: const BorderRadius.all(Radius.circular(Sizes.tagRadius)),
      isStill: false,
      child: Padding(padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 7), child: child),
    ),
  );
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
            ExcludeSemantics(
              child: _Pill(
                child: Text(
                  why,
                  textAlign: TextAlign.center,
                  style: TextStyles.hintStrong.copyWith(color: context.fold.color.text),
                ),
              ),
            ),
        ],
      ),
    ),
  );
}

/// The connection's notice comes and goes over the conversation, which stays where it is. Beside the list, the list has it.
class _Connection extends StatelessWidget {
  const _Connection();

  @override
  Widget build(BuildContext context) => Select(
    isToTellOfConnection,
    builder: (context, isToTell, _) => isToTell
        ? const Padding(
            padding: EdgeInsets.fromLTRB(Sizes.headSide, 0, Sizes.headSide, 10),
            child: _Pill(child: ConnectionBanner.bare()),
          )
        : const SizedBox.shrink(),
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
    final (bot, removed, since) = (this.bot, this.removed, waitsSince);
    return Now(
      (_, now) => Semantics(
        container: true,
        label: situationOf(channel: channel, bot: bot, removed: removed, waitsSince: since, now: now),
        // One with no size is left out of what is read.
        child: const SizedBox.square(dimension: 1),
      ),
    );
  }
}

String situationOf({
  required Channel channel,
  required Bot? bot,
  required RemovedBot? removed,
  required Timestamp? waitsSince,
  required DateTime now,
}) {
  if (removed != null) return t.removedBot.on(onDay(removed.removedAt, now));
  if (bot == null) return t.channel.members(channel.botIds.length);
  if (bot.activity != BotActivityKnown.error && waitsSince != null) return time.waitsSince(waitsSince, now);
  return situationText(bot);
}
