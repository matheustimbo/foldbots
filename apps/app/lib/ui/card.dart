import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../words/words.dart';
import 'folded.dart';
import 'icon.dart';
import 'press.dart';
import 'toast.dart';

/// A small letter of the app's own: how a device gets in, a link, what a removal leaves to look at.
class PaperCard extends StatefulWidget {
  const PaperCard({
    required this.head,
    required this.says,
    this.icon,
    this.aside,
    this.wrong = false,
    this.brief = false,
    this.focused = false,
    this.children = const [],
    super.key,
  });

  /// Null: something goes on, and dots say so.
  final Pic? icon;
  final String head;

  /// At the end of the head.
  final Widget? aside;
  final String says;

  /// Something is wrong, and not only over.
  final bool wrong;

  /// Said in passing: its sentence is small.
  final bool brief;

  /// The focus goes to its sentence as it comes, so a screen reader reads it.
  final bool focused;

  /// Under the sentence. Each brings the space above it.
  final List<Widget> children;

  @override
  State<PaperCard> createState() => _PaperCardState();
}

class _PaperCardState extends State<PaperCard> {
  final _says = FocusNode(debugLabel: 'the sentence of a card', skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (widget.focused) _focus();
  }

  @override
  void didUpdateWidget(PaperCard old) {
    super.didUpdateWidget(old);
    if (widget.focused && !old.focused) _focus();
  }

  void _focus() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) _says.requestFocus();
  });

  @override
  void dispose() {
    _says.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final headColor = widget.wrong ? context.fold.color.stoppedTalk : talk.letterTitle;
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: Sizes.letterMax),
        child: Folded(
          color: talk.balloon,
          line: talk.border,
          flap: widget.wrong ? SignColors.stopped : talk.fold,
          child: Padding(
            padding: EdgeInsets.fromLTRB(18, 16, 18, widget.brief ? 15 : 18),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.only(right: 8),
                  child: CustomPaint(
                    painter: DashedUnder(talk.border),
                    child: Padding(
                      padding: const EdgeInsets.only(bottom: 12),
                      // Each keeps its words together: what does not fit beside the title goes under it.
                      child: Wrap(
                        alignment: WrapAlignment.spaceBetween,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        spacing: 7,
                        children: [
                          Row(
                            mainAxisSize: MainAxisSize.min,
                            spacing: 7,
                            children: [
                              if (widget.icon case final icon?)
                                PicIcon(icon, size: 17, stroke: 1.9, color: headColor)
                              else
                                SizedBox.square(
                                  dimension: 17,
                                  child: Center(child: Dots.sign(size: 4, gap: 3, color: headColor)),
                                ),
                              Flexible(
                                child: Text(
                                  widget.head,
                                  style: TextStyles.noteStrong.copyWith(color: headColor, height: 1.4),
                                ),
                              ),
                            ],
                          ),
                          if (widget.aside case final aside?)
                            DefaultTextStyle.merge(
                              style: TextStyles.note.copyWith(color: talk.support),
                              child: aside,
                            ),
                        ],
                      ),
                    ),
                  ),
                ),
                SizedBox(height: widget.brief ? 11 : 13),
                Semantics(
                  container: true,
                  header: true,
                  child: Focus(
                    focusNode: _says,
                    child: Text(widget.says, style: widget.brief ? TextStyles.answered : TextStyles.question),
                  ),
                ),
                ...widget.children,
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The dashed line at the foot of what is over it, as under the head of a letter.
class DashedUnder extends CustomPainter {
  const DashedUnder(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..strokeWidth = 1;
    final y = size.height - 0.5;
    for (var x = 0.0; x < size.width; x += 5) {
      canvas.drawLine(Offset(x, y), Offset((x + 3).clamp(0, size.width), y), paint);
    }
  }

  @override
  bool shouldRepaint(DashedUnder old) => old.color != color;
}

/// Something that went wrong, beside its sign.
class Trouble extends StatelessWidget {
  const Trouble(this.says, {this.live = true, super.key});
  final String says;

  /// It just happened, and a screen reader says it.
  final bool live;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color.stoppedTalk;
    return Semantics(
      container: true,
      liveRegion: live,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 8,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: PicIcon(Pic.stop, size: 17, stroke: 1.9, color: color),
          ),
          Expanded(
            child: Text(says, style: TextStyles.hintStrong.copyWith(color: color)),
          ),
        ],
      ),
    );
  }
}

/// A text the owner takes elsewhere, and the button that copies it.
class CopyBox extends StatefulWidget {
  const CopyBox({
    required this.text,
    required this.copied,
    this.value,
    this.code = false,
    this.bare = false,
    this.over = 10,
    super.key,
  });

  /// As the box shows it.
  final String text;

  /// What is copied. Null: [text].
  final String? value;

  /// What the page says then.
  final String copied;

  /// Shown whole, in as many lines as it takes.
  final bool code;

  /// On a ground that is there already.
  final bool bare;

  /// The space over it.
  final double over;

  @override
  State<CopyBox> createState() => _CopyBoxState();
}

class _CopyBoxState extends State<CopyBox> {
  static const _says = Duration(milliseconds: 2200);
  Timer? _done;

  Future<void> _copy() async {
    final toaster = Toaster.of(context);
    try {
      await Clipboard.setData(ClipboardData(text: widget.value ?? widget.text));
    } on Object {
      return toaster.say(t.copy.failed);
    }
    toaster.say(widget.copied);
    if (!mounted) return;
    _done?.cancel();
    setState(() => _done = Timer(_says, () => setState(() => _done = null)));
  }

  @override
  void dispose() {
    _done?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return Padding(
      padding: EdgeInsets.only(top: widget.over),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: widget.bare ? null : talk.background,
          borderRadius: const BorderRadius.all(Radius.circular(12)),
        ),
        child: Padding(
          padding: widget.bare ? const EdgeInsets.only(top: 4) : const EdgeInsets.fromLTRB(14, 4, 4, 4),
          child: Row(
            spacing: 10,
            children: [
              Expanded(
                child: Text(
                  widget.text,
                  style: widget.code ? TextStyles.hintStrong : TextStyles.hint,
                  maxLines: widget.code ? null : 1,
                  overflow: widget.code ? null : TextOverflow.ellipsis,
                ),
              ),
              Press(
                onPress: _copy,
                color: talk.answer,
                radius: const BorderRadius.all(Radius.circular(9)),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minWidth: 86, minHeight: Sizes.touch),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    child: Center(
                      widthFactor: 1,
                      heightFactor: 1,
                      child: Text(
                        _done == null ? t.copy.copy : t.copy.copied,
                        style: TextStyles.strong.copyWith(color: talk.answerText),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Something goes on. What it is, a text beside it says.
class Dots extends StatefulWidget {
  const Dots({this.color, super.key}) : size = 7, gap = 5, height = 22;

  /// Beside small words.
  const Dots.small({this.color, super.key}) : size = 5, gap = 5, height = 18;

  /// In the place of a picture.
  const Dots.sign({required this.size, required this.gap, this.color, super.key}) : height = size;

  /// Null: that of what is said in passing. In a button, that of its words.
  final Color? color;

  /// Of each.
  final double size;
  final double gap;
  final double height;

  @override
  State<Dots> createState() => _DotsState();
}

class _DotsState extends State<Dots> with SingleTickerProviderStateMixin {
  late final _turn = AnimationController(vsync: this, duration: const Duration(seconds: 1));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (Motion.isReduced(context)) {
      _turn.stop();
    } else if (!_turn.isAnimating) {
      unawaited(_turn.repeat());
    }
  }

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: CustomPaint(
      size: Size(3 * widget.size + 2 * widget.gap, widget.height),
      painter: _DotsPainter(_turn, widget.color ?? context.talk.support, widget.size / 2, widget.gap),
    ),
  );
}

class _DotsPainter extends CustomPainter {
  _DotsPainter(this.turn, this.color, this.radius, this.gap) : super(repaint: turn);
  final Animation<double> turn;
  final Color color;
  final double radius;
  final double gap;

  @override
  void paint(Canvas canvas, Size size) {
    for (var i = 0; i < 3; i++) {
      // From faint to full at 0.3 of its turn, and back at 0.6. Each starts 0.15 after the one before.
      final at = (turn.value - 0.15 * i) % 1;
      final near = (1 - (at - 0.3).abs() / 0.3).clamp(0.0, 1.0);
      final alpha = 0.35 + 0.65 * Curves.ease.transform(near);
      canvas.drawCircle(
        Offset(radius + (2 * radius + gap) * i, size.height / 2),
        radius,
        Paint()..color = color.withValues(alpha: color.a * alpha),
      );
    }
  }

  @override
  bool shouldRepaint(_DotsPainter old) => old.color != color || old.radius != radius || old.gap != gap;
}
