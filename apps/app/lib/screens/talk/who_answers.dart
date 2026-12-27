import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/router.dart';
import '../../store/answerers.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../words/channel_editor_pt_br.dart';

final _words = channelEditorWords.who;

/// How many of the chosen the placeholder and the line on a phone call by name.
const _named = 2;

/// The name of who the field writes to. Null: that of the conversation.
String? writesTo(Answering? who, {bool aloud = false}) => who == null || who.chosen.isEmpty
    ? null
    : _words.some([for (final bot in who.chosen) aloud ? bot.name : isolate(bot.name)], _named);

/// The field in the colour of the only bot that answers.
class AnswererGround extends StatelessWidget {
  const AnswererGround({required this.who, required this.child, super.key});
  final Answering? who;
  final Widget child;

  @override
  Widget build(BuildContext context) => switch (who?.chosen) {
    [final one] => TalkGround(paint: paintOf(one.look), child: child),
    _ => child,
  };
}

/// Over the words of the field: who answers, by their faces. With nobody chosen, all of them do.
class WhoAnswers extends StatefulWidget {
  const WhoAnswers({required this.who, required this.onChoose, super.key});
  final Answering who;

  /// Only these answer from now on. Empty: all of them.
  final ValueChanged<List<BotId>> onChoose;

  @override
  State<WhoAnswers> createState() => WhoAnswersState();
}

class WhoAnswersState extends State<WhoAnswers> {
  bool _isOpen = false;
  final _back = FocusNode(debugLabel: 'back to all');
  final _first = FocusNode(debugLabel: 'the first who answers');

  static const _face = 28.0;
  static const _wide = 41.0;
  static const _press = 44.0;

  @override
  void dispose() {
    _back.dispose();
    _first.dispose();
    super.dispose();
  }

  /// What the line opened goes away.
  void close() {
    if (_isOpen) setState(() => _isOpen = false);
  }

  /// The keyboard is on something of the line.
  bool get hasFocus => FocusManager.instance.primaryFocus?.context?.findAncestorStateOfType<WhoAnswersState>() == this;

  void _toAll() {
    // The button is gone then.
    if (_back.hasFocus) _first.requestFocus();
    widget.onChoose(const []);
  }

  void _toggle(Bot bot, {required bool on}) {
    final Answering(:all, :chosen) = widget.who;
    final next = [
      for (final each in all)
        if (each.botId == bot.botId ? on : chosen.contains(each)) each.botId,
    ];
    widget.onChoose(next.length == all.length ? const [] : next);
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final talk = context.talk;
      final Answering(:all, :chosen, :isLost) = widget.who;
      final scale = MediaQuery.textScalerOf(context).scale(1);
      // The faces stand in the line when its words have room beside them.
      final isInline = all.length * _wide + 160 * scale <= box.maxWidth;
      final isOpen = _isOpen && !isInline;
      final isSome = chosen.isNotEmpty || isLost;
      final line = Row(
        children: [
          Expanded(child: _says(context, most: box.maxWidth >= 520 ? 3 : _named)),
          if (isInline)
            for (final (at, bot) in all.indexed)
              _Choice(
                bot,
                isOn: chosen.contains(bot),
                isDim: isSome,
                size: _face,
                focusNode: at == 0 ? _first : null,
                onToggle: (on) => _toggle(bot, on: on),
              )
          else
            _Opens(
              bots: chosen.isEmpty ? all : chosen,
              isOpen: isOpen,
              focusNode: _first,
              onPress: () => setState(() => _isOpen = !_isOpen),
            ),
          const SizedBox(width: 4),
        ],
      );
      final whole = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          DecoratedBox(
            decoration: BoxDecoration(
              color: isSome ? talk.send.withValues(alpha: 0.2) : null,
              border: Border(
                bottom: BorderSide(color: isSome ? talk.send.withValues(alpha: 0.45) : context.fold.color.edge),
              ),
            ),
            child: ConstrainedBox(
              constraints: BoxConstraints(minHeight: isSome ? 54 : _press),
              child: Align(heightFactor: 1, child: line),
            ),
          ),
          if (isOpen) _names(context, box.maxWidth, scale),
        ],
      );
      return isOpen ? Closes(onClose: close, child: whole) : whole;
    },
  );

  Widget _says(BuildContext context, {required int most}) {
    final Answering(:all, :chosen, :isLost) = widget.who;
    final support = context.talk.support;
    if (chosen.isEmpty && !isLost) {
      return Padding(
        padding: const EdgeInsets.fromLTRB(18, 8, 6, 8),
        child: Semantics(
          container: true,
          liveRegion: true,
          child: Text(_words.all, style: TextStyles.hint.copyWith(color: support)),
        ),
      );
    }
    final silent = [
      for (final bot in all)
        if (!chosen.contains(bot)) bot.name,
    ];
    // Null: only the chosen are left in the channel.
    String? rest(String Function(String) as) => isLost
        ? _words.noneLeftSays
        : silent.isEmpty
        ? null
        : silent.length == 1
        ? _words.oneDoesNot(as(silent.single))
        : _words.othersDoNot(silent.length);
    String only(String Function(String) as, int most) =>
        isLost ? _words.noneLeft : _words.only(_words.some([for (final bot in chosen) as(bot.name)], most));
    String aloud(String name) => name;
    return Semantics(
      container: true,
      liveRegion: isLost,
      child: Press(
        label: [only(aloud, chosen.length), ?rest(aloud), _words.backToAll].join('. '),
        focusNode: _back,
        onPress: _toAll,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 6, 4, 6),
          child: Row(
            children: [
              PicIcon(Pic.close, size: 17, color: context.talk.strong),
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(only(isolate, most), style: TextStyles.choice.copyWith(fontWeight: FontWeight.w600)),
                    if (rest(isolate) case final rest?) Text(rest, style: TextStyles.note.copyWith(color: support)),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// All of them with their names, in a window with little room as many lines as it has, and the rest by scrolling.
  Widget _names(BuildContext context, double width, double scale) {
    final Answering(:all, :chosen, :isLost) = widget.who;
    const side = 6.0;
    final inLine = max(2, min(4, (width - 2 * side) ~/ (78 * scale)));
    final each = (width - 2 * side) / inLine;
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: MediaQuery.heightOf(context) * 0.34),
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(side),
        child: Wrap(
          children: [
            for (final bot in all)
              SizedBox(
                width: each,
                child: _Choice(
                  bot,
                  isOn: chosen.contains(bot),
                  isDim: chosen.isNotEmpty || isLost,
                  size: 32,
                  isNamed: true,
                  onToggle: (on) => _toggle(bot, on: on),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// The face of one of them, which a press chooses and another leaves.
class _Choice extends StatelessWidget {
  const _Choice(
    this.bot, {
    required this.isOn,
    required this.isDim,
    required this.size,
    required this.onToggle,
    this.isNamed = false,
    this.focusNode,
  });
  final Bot bot;
  final bool isOn;

  /// Others were chosen, or this one.
  final bool isDim;
  final double size;
  final bool isNamed;
  final FocusNode? focusNode;
  final ValueChanged<bool> onToggle;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.talk(paintOf(bot.look)).send;
    final face = DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.all(Radius.circular(size * 0.42)),
        border: Border.all(width: 2, color: isOn ? color : color.withValues(alpha: 0)),
      ),
      child: Padding(
        padding: const EdgeInsets.all(4),
        child: Avatar.still(bot, size: size),
      ),
    );
    return CheckPress(
      checked: isOn,
      onToggle: onToggle,
      label: bot.job == null ? bot.name : '${bot.name}, ${bot.job}',
      focusNode: focusNode,
      radius: const BorderRadius.all(Radius.circular(14)),
      hoverColor: context.fold.color.wash,
      child: ConstrainedBox(
        constraints: BoxConstraints(minWidth: WhoAnswersState._wide, minHeight: isNamed ? 68 : WhoAnswersState._press),
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: AnimatedOpacity(
            opacity: isOn || !isDim ? 1 : (isNamed ? 0.5 : 0.34),
            duration: Motion.of(context, Motion.menuOut),
            child: isNamed
                ? Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 4),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      spacing: 2,
                      children: [
                        face,
                        Text(isolate(bot.name), textAlign: TextAlign.center, style: TextStyles.note),
                      ],
                    ),
                  )
                : face,
          ),
        ),
      ),
    );
  }
}

/// The faces one over the other, and what opens all of them.
class _Opens extends StatelessWidget {
  const _Opens({required this.bots, required this.isOpen, required this.focusNode, required this.onPress});
  final List<Bot> bots;
  final bool isOpen;
  final FocusNode focusNode;
  final VoidCallback onPress;

  static const _size = 23.0;
  static const _step = 16.0;

  @override
  Widget build(BuildContext context) => Press(
    label: _words.choose,
    expanded: isOpen,
    focusNode: focusNode,
    onPress: onPress,
    radius: const BorderRadius.all(Radius.circular(14)),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minWidth: 44, minHeight: 44),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 9),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.center,
          spacing: 6,
          children: [
            if (!isOpen)
              SizedBox(
                width: _size + _step * (bots.length - 1),
                height: _size,
                child: Stack(
                  children: [
                    for (final (at, bot) in bots.indexed)
                      Positioned(
                        left: at * _step,
                        child: Avatar.still(bot, size: _size),
                      ),
                  ],
                ),
              ),
            RotatedBox(
              quarterTurns: isOpen ? 0 : 2,
              child: PicIcon(Pic.chevronDown, size: 17, color: context.talk.support),
            ),
          ],
        ),
      ),
    ),
  );
}

/// Over a message of the owner's, for whom it was, when it was not for all.
class SentTo extends StatelessWidget {
  const SentTo(this.to, {super.key});
  final List<BotId> to;

  @override
  Widget build(BuildContext context) => Select(
    (state) => _words.listed([for (final id in to) _name(state, id)]),
    builder: (context, names, _) => Text(
      _words.sentTo(names),
      textAlign: TextAlign.right,
      style: TextStyles.note.copyWith(color: context.talk.dates),
    ),
  );

  /// One that was removed still has its name, for as long as the service tells it.
  static String _name(ClientState state, BotId id) {
    final name = botById(state, id)?.name ?? state.removedBots?.where((bot) => bot.botId == id).firstOrNull?.name;
    return name == null ? _words.gone : isolate(name);
  }
}
