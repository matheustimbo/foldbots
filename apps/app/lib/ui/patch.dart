import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../words/words.dart';
import 'icon.dart';
import 'press.dart';
import 'scroll_box.dart';

/// Of the ground of a code.
const codeCorner = Radius.circular(Sizes.patchRadius);

enum _Line { same, went, came, aside }

/// What a bot says it changed, line by line, under a row that closes it. The marks before the lines are the bot's own,
/// and so is all of the text: the colours only repeat them.
class PatchView extends StatefulWidget {
  const PatchView(this.text, {super.key});
  final String text;

  @override
  State<PatchView> createState() => _PatchViewState();
}

class _PatchViewState extends State<PatchView> {
  static const _rowHeight = 29.0;
  bool _isOpen = true;

  /// The file that the patch itself names, and only when it is one.
  static String? _fileOf(List<String> lines) {
    final names = {
      for (final line in lines)
        if (line.startsWith('+++ ')) line.substring(4).split('\t').first.trim(),
    };
    if (names.length != 1 || names.single.isEmpty || names.single == '/dev/null') return null;
    return names.single.startsWith('b/') ? names.single.substring(2) : names.single;
  }

  static List<_Line> _kinds(List<String> lines) => [
    for (final (at, line) in lines.indexed)
      if (line.startsWith('@@') ||
          line.startsWith('--- ') && at + 1 < lines.length && lines[at + 1].startsWith('+++ ') ||
          line.startsWith('+++ ') && at > 0 && lines[at - 1].startsWith('--- '))
        _Line.aside
      else if (line.startsWith('-'))
        _Line.went
      else if (line.startsWith('+'))
        _Line.came
      else
        _Line.same,
  ];

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final lines = widget.text.split('\n');
    final kinds = _kinds(lines);
    final style = TextStyles.command.copyWith(height: _rowHeight / TextStyles.command.fontSize!);
    final row = MediaQuery.textScalerOf(context).scale(_rowHeight);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: ClipRRect(
        borderRadius: const BorderRadius.all(codeCorner),
        child: ColoredBox(
          color: talk.balloon,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SelectionContainer.disabled(
                child: Press(
                  onPress: () => setState(() => _isOpen = !_isOpen),
                  expanded: _isOpen,
                  radius: const BorderRadius.all(codeCorner),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: Sizes.touch),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
                      child: Row(
                        spacing: 7,
                        children: [
                          PicIcon(Pic.code, size: 17, stroke: 1.75, color: talk.support),
                          Expanded(
                            child: Text(
                              _fileOf(lines) ?? t.conversation.patch,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              textDirection: TextDirection.ltr,
                              style: TextStyles.command.copyWith(color: talk.support),
                            ),
                          ),
                          RotatedBox(
                            quarterTurns: _isOpen ? 0 : 3,
                            child: PicIcon(Pic.chevronDown, size: 17, color: talk.support),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              if (_isOpen)
                CustomPaint(
                  painter: _Tints(kinds, row),
                  child: Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      heightFactor: 1,
                      child: ScrollBox(
                        label: t.conversation.code,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 11),
                          child: Text.rich(
                            TextSpan(
                              children: [
                                for (final (at, line) in lines.indexed)
                                  TextSpan(
                                    text: at == lines.length - 1 ? line : '$line\n',
                                    style: TextStyle(
                                      color: switch (kinds[at]) {
                                        _Line.went => color.stoppedTalk,
                                        _Line.came => color.finished,
                                        _Line.aside => talk.support,
                                        _Line.same => color.text,
                                      },
                                    ),
                                  ),
                              ],
                            ),
                            softWrap: false,
                            style: style,
                            strutStyle: StrutStyle.fromTextStyle(style, forceStrutHeight: true),
                            textDirection: TextDirection.ltr,
                          ),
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

/// From side to side under the lines that went and came. It stays while they scroll.
class _Tints extends CustomPainter {
  const _Tints(this.kinds, this.row);
  final List<_Line> kinds;
  final double row;

  @override
  void paint(Canvas canvas, Size size) {
    for (final (at, kind) in kinds.indexed) {
      final color = switch (kind) {
        _Line.went => SignColors.removed,
        _Line.came => SignColors.added,
        _ => null,
      };
      if (color != null) canvas.drawRect(Rect.fromLTWH(0, at * row, size.width, row), Paint()..color = color);
    }
  }

  @override
  bool shouldRepaint(_Tints old) => old.kinds != kinds || old.row != row;
}
