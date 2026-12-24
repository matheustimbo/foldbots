import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/notices.dart';
import '../../store/channels.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../ui/toast.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'composer.dart';
import 'facts.dart';
import 'log.dart';
import 'memory.dart';
import 'open_talk.dart';
import 'seams.dart';
import 'talk_header.dart';
import 'talk_log.dart';

/// A conversation: `Conversation.tsx`. Its messages as one scroll, the letters that wait at the end, and the field. A
/// bot's own conversation shows it at the top only, and wears its colours. A channel shows who says each line.
class TalkScreen extends StatefulWidget {
  const TalkScreen(this.channelId, {super.key});
  final ChannelId channelId;

  @override
  State<TalkScreen> createState() => _TalkScreenState();
}

class _TalkScreenState extends State<TalkScreen> {
  late final OpenTalk _talk;
  final _pencil = FocusNode(debugLabel: 'the pencil of a conversation');
  final _composer = GlobalKey<ComposerState>();
  bool _isOpen = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_isOpen) return;
    _isOpen = true;
    _talk = OpenTalk(
      shown: ClientScope.of(context),
      channelId: widget.channelId,
      memory: PageMemory.of(context).one(TalkMemory.new),
      toaster: Toaster.of(context),
    );
    // Opening a conversation moves the focus to its title, so that who uses the keyboard or a screen reader lands in it.
    // Who comes back from the page that edits its bot lands where they left.
    final edited = RouterScope.of(context).last is EditBotRoute;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) (edited && _pencil.context != null ? _pencil : _talk.title).requestFocus();
    });
  }

  @override
  void dispose() {
    _talk.dispose();
    _pencil.dispose();
    super.dispose();
  }

  /// Beside the list, what the owner types with the conversation in focus goes to its field.
  KeyEventResult _typed(FocusNode _, KeyEvent event) {
    final character = event.character;
    final keys = HardwareKeyboard.instance;
    if (event is! KeyDownEvent ||
        character == null ||
        character.length != 1 ||
        character.codeUnitAt(0) <= 0x20 ||
        character.codeUnitAt(0) == 0x7F ||
        keys.isControlPressed ||
        keys.isMetaPressed ||
        keys.isAltPressed ||
        !context.shellWidth.beside ||
        isWriting()) {
      return KeyEventResult.ignored;
    }
    final composer = _composer.currentState;
    if (composer == null) return KeyEventResult.ignored;
    _talk.field.requestFocus();
    composer.edit('${_talk.draft.text}$character');
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Select(
    (state) => switch (talkIn(state, widget.channelId)) {
      null => null,
      final channel => switch (directBot(state, channel)) {
        null => (paint: BotPaint.channel, name: channelName(state, channel)),
        final bot => (paint: paintOf(bot.look), name: calledBy(bot)),
      },
    },
    builder: (context, open, _) => open == null
        ? const SizedBox.shrink()
        : TalkGround(
            paint: open.paint,
            child: Builder(builder: (context) => _look(context, open.name)),
          ),
  );

  Widget _look(BuildContext context, String name) {
    final beside = context.shellWidth.beside;
    final color = context.fold.color;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: t.conversation.messages(name),
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onKeyEvent: _typed,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: context.talk.background,
            border: beside
                ? Border(
                    left: BorderSide(color: color.border, width: Sizes.border),
                  )
                : null,
          ),
          child: DefaultTextStyle.merge(
            style: TextStyle(color: color.text),
            child: Column(
              key: _talk.box,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                TalkHeader(talk: _talk, pencil: _pencil),
                // Beside the list, the list has it.
                if (!beside) NoticesStrip(onLast: _talk.title.requestFocus),
                Expanded(child: TalkLogView(talk: _talk)),
                _Writing(talk: _talk, composer: _composer),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Under the log: what arrived out of sight, why a text waits, and the field.
class _Writing extends StatelessWidget {
  const _Writing({required this.talk, required this.composer});
  final OpenTalk talk;
  final GlobalKey<ComposerState> composer;

  void _resume() {
    final bot = botOf(talk.state, talk.channelId);
    if (bot != null) talk.client.setPaused(bot.botId, paused: false);
  }

  @override
  Widget build(BuildContext context) {
    final short = isShort(context);
    final gap = short ? 4.0 : 8.0;
    final under = short ? 4.0 : (context.shellWidth.beside ? 14.0 : 10.0);
    final below = MediaQuery.paddingOf(context).bottom + MediaQuery.viewInsetsOf(context).bottom;
    return Padding(
      padding: EdgeInsets.fromLTRB(16, 0, 16, under + below),
      child: Center(
        heightFactor: 1,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 668),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              ValueListenableBuilder(
                valueListenable: talk.log.news,
                builder: (context, news, _) => news == null
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: EdgeInsets.only(bottom: gap),
                        child: Center(heightFactor: 1, child: _NewsSign(news, onPress: talk.toNews)),
                      ),
              ),
              Select(
                (state) => heldBack(state, botOf(state, talk.channelId), talk.channelId),
                builder: (context, held, _) {
                  final seam = held == null
                      ? null
                      : TalkSeams.held(says: held.says, onResume: held.isPaused ? _resume : null);
                  return seam == null
                      ? const SizedBox.shrink()
                      : Padding(
                          padding: EdgeInsets.only(bottom: gap),
                          child: seam,
                        );
                },
              ),
              Select(
                (state) => removedIn(state, talk.channelId),
                builder: (context, removed, _) =>
                    removed == null ? Composer(key: composer, talk: talk) : _RemovedEnd(talk: talk, bot: removed),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// What arrived below. It stands under the log and not over it: it must hide nothing of a request.
class _NewsSign extends StatelessWidget {
  const _NewsSign(this.news, {required this.onPress});
  final News news;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final words = t.conversation.news;
    final color = context.fold.color.text;
    const radius = BorderRadius.all(Radius.circular(18));
    return Press(
      onPress: onPress,
      radius: radius,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: context.talk.balloon,
          borderRadius: radius,
          border: Border.all(color: context.talk.border),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 36),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 4),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 6,
              children: [
                Flexible(
                  child: Text(
                    news == News.request ? words.request : words.message,
                    style: TextStyles.hintStrong.copyWith(color: color),
                  ),
                ),
                PicIcon(Pic.chevronDown, size: 16, stroke: 2.4, color: color),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// In the place of the field, once the bot is removed: the conversation can still be read, and so can what the owner
/// had written.
class _RemovedEnd extends StatelessWidget {
  const _RemovedEnd({required this.talk, required this.bot});
  final OpenTalk talk;
  final RemovedBot bot;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.talk.balloon,
      borderRadius: const BorderRadius.all(Radius.circular(16)),
      border: Border.all(color: context.talk.border),
    ),
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 13),
      child: ListenableBuilder(
        listenable: talk.draft,
        builder: (context, _) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Now(
              (context, now) =>
                  Text(t.removedBot.left(isolate(bot.name), onDay(bot.removedAt, now)), style: TextStyles.hint),
            ),
            if (!isBlank(talk.draft.text)) ...[
              Text(t.removedBot.unsent, style: TextStyles.hint),
              ConstrainedBox(
                constraints: BoxConstraints(maxHeight: MediaQuery.heightOf(context) * 0.3),
                child: SingleChildScrollView(child: Said(talk.draft.text, style: TextStyles.body)),
              ),
            ],
          ],
        ),
      ),
    ),
  );
}
