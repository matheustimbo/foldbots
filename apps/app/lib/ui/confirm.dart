import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../words/words.dart';
import 'aloud.dart';
import 'answer.dart';
import 'asking.dart';

/// A button for what cannot be taken back. The first press only makes it ask, in its own place ([Asking.passing]), and
/// it has room for both of its texts from the start, so nothing moves when it does.
///
/// ```dart
/// Confirm(of: requestId, says: t.request.deny, does: t.request.denyDoes, onConfirm: () => client.answer(…))
/// ```
class Confirm extends StatefulWidget {
  /// A button among answers.
  const Confirm({
    required this.of,
    required this.says,
    required this.does,
    required this.onConfirm,
    this.disabled = false,
    this.loses,
    super.key,
  }) : style = null,
       builder = null;

  /// Words with a line under them, inside a text of the app.
  const Confirm.link({
    required this.of,
    required this.says,
    required this.does,
    required this.onConfirm,
    required TextStyle this.style,
    this.loses,
    super.key,
  }) : disabled = false,
       builder = null;

  /// One with a look of its own. What [builder] gives has the same size whether it asks or not.
  const Confirm.custom({
    required this.of,
    required this.says,
    required this.does,
    required this.onConfirm,
    required Widget Function(BuildContext context, Asking asking, Widget Function(Widget child) control) this.builder,
    this.loses,
    super.key,
  }) : style = null,
       disabled = false;

  /// All of what it is about: the request and what it asks, or the text.
  final String of;
  final String says;

  /// What will happen, for a screen reader.
  final String does;
  final VoidCallback onConfirm;
  final bool disabled;

  /// Whether there is anything to lose now. Without it there always is.
  final bool Function()? loses;
  final TextStyle? style;
  final Widget Function(BuildContext context, Asking asking, Widget Function(Widget child) control)? builder;

  @override
  State<Confirm> createState() => _ConfirmState();
}

class _ConfirmState extends State<Confirm> {
  final _asking = Asking.passing();

  @override
  void initState() {
    super.initState();
    _asking.about(widget.of);
  }

  @override
  void didUpdateWidget(Confirm old) {
    super.didUpdateWidget(old);
    _asking.about(widget.of);
  }

  @override
  void dispose() {
    _asking.dispose();
    super.dispose();
  }

  AskPress _press(Widget child, {String? label}) => AskPress(
    asking: _asking,
    onConfirm: widget.onConfirm,
    loses: widget.loses,
    label: label,
    radius: AnswerFace.radius,
    child: child,
  );

  Widget _look(BuildContext context) {
    final asks = _asking.isAsking;
    final stopped = context.fold.color.stoppedTalk;
    if (widget.builder case final builder?) {
      return builder(
        context,
        _asking,
        (child) => _press(child, label: asks ? t.confirm.asks(widget.says) : widget.says),
      );
    }
    if (widget.style case final style?) {
      return _press(
        ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 32),
          child: _BothTexts(
            says: widget.says,
            asks: asks,
            style: style.copyWith(color: asks ? stopped : null, decoration: TextDecoration.underline),
          ),
        ),
      );
    }
    final color = widget.disabled ? null : (asks ? stopped : context.talk.answerText);
    final face = AnswerFace(
      disabled: widget.disabled,
      ring: asks ? stopped : null,
      child: _BothTexts(
        says: widget.says,
        asks: asks,
        style: AnswerFace.text.copyWith(color: color),
      ),
    );
    return widget.disabled ? DisabledAnswer(child: face) : _press(face);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _asking,
    builder: (context, _) => Stack(
      fit: StackFit.passthrough,
      children: [
        _look(context),
        Positioned(
          left: 0,
          top: 0,
          child: Aloud(
            _asking.isAsking
                ? t.confirm.again(widget.does)
                : _asking.wasWithdrawn
                ? t.confirm.withdrawn
                : null,
          ),
        ),
      ],
    ),
  );
}

/// What it says and what it asks, one over the other, and only one to be seen.
class _BothTexts extends StatelessWidget {
  const _BothTexts({required this.says, required this.asks, required this.style});
  final String says;
  final bool asks;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    // The one that is not seen has its room, and a screen reader does not hear it.
    Widget text(String text, {required bool shown}) => ExcludeSemantics(
      excluding: !shown,
      child: Visibility.maintain(
        visible: shown,
        child: Text(text, style: style, textAlign: TextAlign.center),
      ),
    );
    return Stack(
      alignment: Alignment.center,
      children: [
        text(says, shown: !asks),
        text(t.confirm.asks(says), shown: asks),
      ],
    );
  }
}
