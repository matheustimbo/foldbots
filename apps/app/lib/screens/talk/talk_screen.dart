import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/notices.dart';
import '../../shell/swipe_back.dart';
import '../../store/channels.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/carry.dart';
import '../../ui/covered.dart';
import '../../ui/icon.dart';
import '../../ui/peek.dart';
import '../../ui/press.dart';
import '../../ui/round_button.dart';
import '../../ui/said.dart';
import '../../ui/toast.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../edit_bot/bot_stands.dart';
import '../table.dart';
import 'boxes.dart';
import 'composer.dart';
import 'facts.dart';
import 'log.dart';
import 'memory.dart';
import 'open_talk.dart' hide Held;
import 'talk_frame.dart';
import 'talk_header.dart';
import 'talk_log.dart';
import 'talk_motion.dart';
import 'task_strip.dart';

/// A conversation: `Conversation.tsx`. Its messages as one scroll, the letters that wait at the end, and the field. A
/// bot's own conversation shows it at the top only, and wears its colours. A channel shows who says each line.
class TalkScreen extends StatefulWidget {
  const TalkScreen(this.channelId, {super.key});
  final ChannelId channelId;

  @override
  State<TalkScreen> createState() => _TalkScreenState();
}

class _TalkScreenState extends State<TalkScreen> with TickerProviderStateMixin, WidgetsBindingObserver {
  late final OpenTalk _talk;
  late final _motion = TalkMotion(this);
  final _actions = FocusNode(debugLabel: 'the actions of a conversation');
  final _composer = GlobalKey<ComposerState>();
  bool _isOpen = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Now it stands beside the conversation.
    if (context.shellWidth == ShellWidth.three && _isProfileOpen) {
      _swipe?.reset();
      _isProfileOpen = _talk.isBehind = false;
      _profileIsThere();
    }
    if (_isOpen) return;
    _isOpen = true;
    WidgetsBinding.instance.addObserver(this);
    _talk = OpenTalk(
      shown: ClientScope.of(context),
      channelId: widget.channelId,
      memory: PageMemory.of(context).one(TalkMemory.new),
      toaster: Toaster.of(context),
      motion: _motion,
    );
    final memory = _talk.memory;
    if (memory.profile == widget.channelId &&
        RouterScope.of(context).last is EditBotRoute &&
        context.shellWidth != ShellWidth.three) {
      _isProfileOpen = _talk.isBehind = true;
      _profileIsThere();
    }
    memory.profile = null;
    // Opening a conversation moves the focus to its title, so that who uses the keyboard or a screen reader lands in it.
    // Who comes back from the page that edits its bot lands where they left.
    if (!_isProfileOpen) _motion.enter();
    onceHere(() {
      _talk.come();
      final edited = RouterScope.of(context).last is EditBotRoute;
      final asks = memory.asks.remove(widget.channelId);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && asks != null) return _talk.suggest(asks);
        if (mounted && !_isProfileOpen) (edited && _actions.context != null ? _actions : _talk.title).requestFocus();
      });
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _swipe?.dispose();
    _shows.dispose();
    _arrives.dispose();
    _isHidden.dispose();
    _talk.dispose();
    _motion.dispose();
    _actions.dispose();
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
    composer.type(character);
    return KeyEventResult.handled;
  }

  // The profile, where there is no room for it beside the conversation. It is open or not at once, and only comes and goes
  // to the eye.

  static const _profileTag = Object();
  late final SwipeBack? _swipe = SwipeBack.isHere
      ? SwipeBack(
          this,
          mayBegin: _maySwipeProfile,
          onBegin: _beginProfileSwipe,
          onBack: _finishProfileSwipe,
          onStays: _stayProfileSwipe,
        )
      : null;
  late final _shows = AnimationController(vsync: this, duration: Motion.profile)..addStatusListener(_showed);
  late final _arrives = AnimationController(vsync: this, duration: _arrival);
  final _isHidden = ValueNotifier(false);
  bool _isProfileOpen = false;

  /// Until the last of its groups is there.
  static final _arrival = Motion.rise + const Duration(milliseconds: 240);

  bool _maySwipeProfile() =>
      mounted &&
      _isProfileOpen &&
      _shows.isCompleted &&
      context.shellWidth != ShellWidth.three &&
      RouterScope.of(context).isTopOpen(_profileTag);

  bool _beginProfileSwipe() {
    if (!_isProfileOpen) return false;
    _isHidden.value = false;
    return true;
  }

  bool _finishProfileSwipe() {
    _closeProfile(dragged: true);
    return true;
  }

  void _stayProfileSwipe() {
    if (_isProfileOpen && _shows.isCompleted) _isHidden.value = true;
  }

  void _showed(AnimationStatus status) {
    _isHidden.value = status.isCompleted;
    if (status.isDismissed && mounted) setState(() {});
  }

  void _openProfile() {
    if (_isProfileOpen) return;
    _swipe?.reset();
    _carryTo(FacePlace.profile, Motion.carryProfile);
    setState(() => _isProfileOpen = _talk.isBehind = true);
    if (Motion.isReduced(context)) return _profileIsThere();
    unawaited(_shows.forward());
    unawaited(_arrives.forward(from: 0));
  }

  void _profileIsThere() {
    _arrives.value = 1;
    _shows.value = _isProfileOpen ? 1 : 0;
  }

  void _closeProfile({bool dragged = false}) {
    if (!_isProfileOpen) return;
    _swipe?.reset();
    if (!dragged) _carryTo(FacePlace.head, Motion.carryProfileBack);
    setState(() => _isProfileOpen = _talk.isBehind = false);
    _isHidden.value = false;
    dragged || Motion.isReduced(context) ? _profileIsThere() : unawaited(_shows.reverse());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _talk.title.requestFocus();
    });
  }

  void _carryTo(FacePlace place, Duration time) {
    final bot = botOf(_talk.state, widget.channelId);
    final layer = CarryLayer.maybeOf(context);
    if (bot == null || layer == null) return;
    final id = bot.botId.value;
    final from = layer.rectOf(id, [place == FacePlace.head ? FacePlace.profile : FacePlace.head]);
    layer.carry(id, from: from, places: [place], time: time);
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(() {
    _profileIsThere();
    _motion.stop();
  });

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
            child: Builder(builder: (context) => _withProfile(context, _look(context, open.name))),
          ),
  );

  Widget _withProfile(BuildContext context, Widget talk) {
    final isOpen = _isProfileOpen;
    final swipe = _swipe;
    final under = Behind(
      isBehind: isOpen,
      isHidden: _isHidden,
      child: ExcludeFocus(
        excluding: isOpen,
        child: ExcludeSemantics(
          excluding: isOpen,
          child: IgnorePointer(
            ignoring: isOpen,
            child: Stack(fit: StackFit.expand, children: [talk, ReceiptLayer(_motion)]),
          ),
        ),
      ),
    );
    final over = isOpen || _shows.value > 0
        ? IgnorePointer(
            ignoring: !isOpen,
            child: ExcludeFocus(
              excluding: !isOpen,
              child: ExcludeSemantics(
                excluding: !isOpen,
                child: FadeTransition(
                  opacity: _shows,
                  child: _closesProfile(
                    isOpen: isOpen,
                    child: profileOf(widget.channelId, onClose: _closeProfile, arrives: _arrives),
                  ),
                ),
              ),
            ),
          )
        : null;
    final stack = Stack(
      fit: StackFit.expand,
      children: [
        swipe == null ? under : swipe.layer(isBelow: true, child: under),
        if (over != null) swipe == null ? over : swipe.layer(isBelow: false, child: over),
      ],
    );
    return TalkMotionScope(
      motion: _motion,
      child: swipe == null ? stack : swipe.around(reduced: Motion.isReduced(context), child: stack),
    );
  }

  /// On its way out, it is closed already.
  Widget _closesProfile({required bool isOpen, required Widget child}) => Stack(
    fit: StackFit.expand,
    children: [
      child,
      if (isOpen) Closes(onClose: _closeProfile, tag: _profileTag, child: const SizedBox.shrink()),
    ],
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
            child: TalkFrame(
              key: _talk.box,
              head: TalkHeader(
                talk: _talk,
                actions: _actions,
                onProfile: context.shellWidth == ShellWidth.three ? null : _openProfile,
                // Beside the list, the list has it.
                strip: beside ? null : NoticesStrip(onLast: _talk.title.requestFocus),
              ),
              log: TalkLogView(talk: _talk),
              foot: _Writing(talk: _talk, composer: _composer),
              jump: _Jump(_talk),
            ),
          ),
        ),
      ),
    );
  }
}

/// Between the field and the edges of the page.
const _aside = 13.0;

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
  Widget build(BuildContext context) => CoveredBy(builder: (context, room) => _build(context, underHead: room.top));

  Widget _build(BuildContext context, {required double underHead}) {
    final short = isShort(context);
    final gap = short ? 4.0 : 8.0;
    final under = short ? 4.0 : _aside;
    final below = MediaQuery.paddingOf(context).bottom;
    return Padding(
      padding: EdgeInsets.fromLTRB(_aside, 0, _aside, under + below),
      child: Center(
        heightFactor: 1,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: Sizes.composer),
          child: Column(
            mainAxisSize: MainAxisSize.min,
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
                  return held == null
                      ? const SizedBox.shrink()
                      : Padding(
                          padding: EdgeInsets.only(bottom: gap),
                          child: Held(says: held.says, onResume: held.isPaused ? _resume : null),
                        );
                },
              ),
              // The strip has what the rest leaves: the field is always whole.
              Flexible(
                child: Select(
                  (state) => removedIn(state, talk.channelId),
                  builder: (context, removed, _) => removed == null
                      ? Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            Flexible(
                              child: TaskStrip(talk.channelId, gap: short ? 4 : 6, underHead: underHead),
                            ),
                            Composer(key: composer, talk: talk),
                          ],
                        )
                      : _RemovedEnd(talk: talk, bot: removed),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Back to the end of the conversation, from far. What arrived has a button of its own, which goes there too.
class _Jump extends StatelessWidget {
  const _Jump(this.talk);
  final OpenTalk talk;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([talk.log.isAway, talk.log.news]),
    builder: (context, _) => talk.log.isAway.value && talk.log.news.value == null
        ? Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 10),
            child: RoundButton(
              Pic.chevronDown,
              label: t.conversation.toEnd,
              onPress: () {
                talk.log.toEnd();
                // The button goes.
                talk.logFocus.requestFocus();
              },
            ),
          )
        : const SizedBox.shrink(),
  );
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
