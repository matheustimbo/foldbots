import 'dart:math';

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart' hide Link;

import '../platform/device.dart';
import '../store/select.dart';
import '../text/address.dart';
import '../text/marks.dart';
import '../theme/theme.dart';
import '../words/words.dart';
import 'patch.dart';
import 'ring.dart';
import 'said.dart';
import 'scroll_box.dart';

// The text of a message. What a bot writes is read as Markdown (marks.dart) and drawn here, in widgets that load and run
// nothing. The bot is confined and this app is not, so its text must neither reach out of here nor pass for the app's: a
// link shows where it goes, and each piece keeps its direction to itself.

/// The text of a message, and after its last word what the app adds, such as the time: [after] is never inside what the
/// bot wrote.
///
/// While the bot writes, only the last blocks are read and built again.
class MessageText extends StatefulWidget {
  const MessageText(this.message, {this.after, super.key}) : part = null, isOver = false;

  /// Only [part] of its text. [isOver]: the bot writes no more of this part.
  const MessageText.part(this.message, String this.part, {required this.isOver, this.after, super.key});
  final Message message;
  final String? part;
  final bool isOver;
  final Widget? after;

  @override
  State<MessageText> createState() => _MessageTextState();
}

class _MessageTextState extends State<MessageText> {
  final _reader = MarkReader();

  /// What draws each block that was on screen. A block that is over is the same object, and so is its widget.
  var _drawn = Map<Block, Widget>.identity();

  late String _text;
  List<Block>? _blocks;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(MessageText old) {
    super.didUpdateWidget(old);
    if (!identical(old.message, widget.message) || old.part != widget.part || old.isOver != widget.isOver) _read();
  }

  void _read() {
    final Message(:author, :state) = widget.message;
    final text = widget.part ?? widget.message.text;
    final writing = state == MessageStateKnown.writing && !widget.isOver;
    // What is shown by now of a text on its way waits for what the marks at its end are.
    _text = author is BotAuthor && writing ? settled(text) : text;
    _blocks = author is BotAuthor ? _reader.read(_text, writing: writing) : null;
  }

  @override
  Widget build(BuildContext context) {
    final after = widget.after;
    final blocks = _blocks;
    if (blocks == null) {
      _drawn.clear();
      return _Words([Run(inLines(_text))], after: after);
    }
    final last = blocks.lastOrNull;
    final endsInLine = last is Paragraph;
    final before = _drawn;
    _drawn = Map.identity();
    return _Flow(
      blocks: blocks,
      widgets: [
        for (final block in blocks)
          if (endsInLine && after != null && identical(block, last))
            _Words(last.pieces, after: after)
          else
            _drawn[block] = before[block] ?? _BlockView(block),
      ],
      after: endsInLine ? null : after,
    );
  }
}

/// Blocks one under the other, with the room between them that a bot leaves by a blank line.
class _Flow extends StatelessWidget {
  const _Flow({required this.blocks, this.widgets, this.after, this.inItem = false, this.number});
  final List<Block> blocks;

  /// What draws each of them. Null: a [_BlockView].
  final List<Widget>? widgets;
  final Widget? after;
  final bool inItem;

  /// Goes on the line of the first text.
  final String? number;

  double _gapAfter(int i) => switch ((blocks[i], blocks[i + 1])) {
    (Heading(), _) => 4,
    (Paragraph(), Listing()) when inItem => 4,
    _ => Sizes.talkGap,
  };

  @override
  Widget build(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (number case final number? when blocks.firstOrNull is! Paragraph) _Marker(number),
      for (final (i, block) in blocks.indexed)
        Padding(
          padding: EdgeInsets.only(bottom: i < blocks.length - 1 ? _gapAfter(i) : 0),
          child: switch (block) {
            Paragraph(:final pieces) when i == 0 && number != null => _Words(pieces, number: number),
            _ => widgets?[i] ?? _BlockView(block),
          },
        ),
      ?after,
    ],
  );
}

class _BlockView extends StatelessWidget {
  const _BlockView(this.block);
  final Block block;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    switch (block) {
      case Paragraph(:final pieces):
        return _Words(pieces);
      // The headings of the page are the app's: who goes through them by ear must find none that a bot wrote.
      case Heading(:final pieces):
        return _Words(pieces, style: TextStyles.answered);
      case CodeBlock(:final text, isPatch: true):
        return PatchView(text);
      case CodeBlock(:final text):
        return DecoratedBox(
          decoration: BoxDecoration(color: talk.balloon, borderRadius: const BorderRadius.all(codeCorner)),
          child: SizedBox(
            width: double.infinity,
            child: Align(
              alignment: Alignment.centerLeft,
              heightFactor: 1,
              child: ScrollBox(
                label: t.conversation.code,
                radius: codeCorner,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                  child: Text(text, softWrap: false, style: TextStyles.command, textDirection: TextDirection.ltr),
                ),
              ),
            ),
          ),
        );
      case Quote(:final blocks):
        return DecoratedBox(
          decoration: BoxDecoration(
            border: BorderDirectional(start: BorderSide(color: talk.border, width: 3)),
          ),
          child: Padding(
            padding: EdgeInsetsDirectional.only(start: 3 + (_Narrow.of(context) ? 8 : 12)),
            child: _Flow(blocks: blocks),
          ),
        );
      case Listing(:final items):
        return _List(items);
      case final Grid grid:
        return _GridView(grid);
      case Rule():
        return SizedBox(
          width: double.infinity,
          height: 1,
          child: ColoredBox(color: talk.border),
        );
    }
  }
}

/// In a narrow conversation, as on a phone with its text at 200%, a list in a list would leave its text no room: the
/// number goes on the line of its text.
abstract final class _Narrow {
  static bool of(BuildContext context) =>
      MediaQuery.sizeOf(context).width < MediaQuery.textScalerOf(context).scale(16) * 22;
}

class _List extends StatelessWidget {
  const _List(this.items);
  final List<Item> items;

  @override
  Widget build(BuildContext context) {
    final digits = items.fold(0, (most, item) => max(most, item.number == null ? 0 : '${item.number}'.length));
    final narrow = _Narrow.of(context);
    final style = DefaultTextStyle.of(context).style;
    final em = MediaQuery.textScalerOf(context).scale(style.fontSize!);
    final inLine = digits > 0 && narrow;
    // Room for the longest number, which stands before the text.
    final indent = switch (digits) {
      0 => (narrow ? 1 : 1.25) * em,
      _ => (narrow ? 0.5 : digits * 0.6 + 1) * em,
    };
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final (i, Item(:number, :blocks)) in items.indexed)
          Padding(
            padding: EdgeInsets.only(bottom: i < items.length - 1 ? 4 : 0),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  width: indent,
                  child: number == null
                      ? _Bullet(em, line: em * style.height!)
                      : inLine
                      ? null
                      : _Marker('$number.'),
                ),
                Flexible(
                  child: _Flow(blocks: blocks, inItem: true, number: inLine ? '$number.' : null),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

/// The number of an item, as the bot wrote it. It is not selected with the text, as in a browser.
class _Marker extends StatelessWidget {
  const _Marker(this.number);
  final String number;

  @override
  Widget build(BuildContext context) => SelectionContainer.disabled(
    child: Padding(
      padding: const EdgeInsetsDirectional.only(end: 5),
      child: Text(
        number,
        textAlign: TextAlign.end,
        softWrap: false,
        style: TextStyle(color: context.talk.support),
      ),
    ),
  );
}

class _Bullet extends StatelessWidget {
  const _Bullet(this.em, {required this.line});
  final double em;
  final double line;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: line,
    child: Center(
      child: DecoratedBox(
        decoration: BoxDecoration(color: context.talk.support, shape: BoxShape.circle),
        child: SizedBox.square(dimension: em * 0.32),
      ),
    ),
  );
}

/// A wide table scrolls by itself. One with a link does not, because the link's address could be out of sight: its cells
/// go on in the line below when they do not fit.
class _GridView extends StatelessWidget {
  const _GridView(this.grid);
  final Grid grid;

  @override
  Widget build(BuildContext context) {
    final Grid(:head, :rows) = grid;
    final line = BorderSide(color: context.talk.border);
    final columns = rows.fold(head.length, (most, row) => max(most, row.length));
    if (columns == 0) return const SizedBox.shrink();
    Widget cell(List<Piece>? pieces, int i, {required bool isHead, required bool isLast}) => Padding(
      padding: EdgeInsetsDirectional.fromSTEB(0, 6, isLast ? 0 : 12, 6),
      child: pieces == null
          ? const SizedBox.shrink()
          : _Words(pieces, align: i < grid.align.length ? grid.align[i] : null, bold: isHead),
    );
    final still = [head, ...rows].any((row) => row.any((cell) => cell.any((piece) => piece is Link)));
    if (still) {
      return Semantics(
        container: true,
        explicitChildNodes: true,
        role: SemanticsRole.table,
        label: t.conversation.table,
        child: LayoutBuilder(
          builder: (context, room) {
            final most = max(1, head.length);
            final least = min(room.maxWidth, max(96, room.maxWidth / most - 1));
            final fit = max(1, room.maxWidth ~/ least);
            return Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final (r, row) in [head, ...rows].indexed)
                  Semantics(
                    container: true,
                    explicitChildNodes: true,
                    role: SemanticsRole.row,
                    child: DecoratedBox(
                      decoration: BoxDecoration(border: r < rows.length ? Border(bottom: line) : null),
                      child: Column(
                        children: [
                          for (var from = 0; from < row.length; from += fit)
                            Row(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                for (var i = from; i < from + fit; i++)
                                  Expanded(
                                    child: i >= row.length
                                        ? const SizedBox.shrink()
                                        : Semantics(
                                            container: true,
                                            role: r == 0 ? SemanticsRole.columnHeader : SemanticsRole.cell,
                                            child: cell(row[i], i, isHead: r == 0, isLast: i == row.length - 1),
                                          ),
                                  ),
                              ],
                            ),
                        ],
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
      );
    }
    return ScrollBox(
      label: t.conversation.table,
      narrows: true,
      child: Table(
        defaultColumnWidth: const IntrinsicColumnWidth(),
        border: TableBorder(horizontalInside: line),
        children: [
          for (final (r, row) in [head, ...rows].indexed)
            TableRow(
              children: [
                for (var i = 0; i < columns; i++)
                  cell(row.elementAtOrNull(i), i, isHead: r == 0, isLast: i == columns - 1),
              ],
            ),
        ],
      ),
    );
  }
}

/// The pieces of one text in line. Their direction comes from their own first letter.
class _Words extends StatefulWidget {
  const _Words(this.pieces, {this.style, this.align, this.bold = false, this.number, this.after});
  final List<Piece> pieces;
  final TextStyle? style;
  final CellAlign? align;
  final bool bold;
  final String? number;
  final Widget? after;

  @override
  State<_Words> createState() => _WordsState();
}

/// The part of a [_Words] that opens an address.
class _Way {
  _Way(this.to, VoidCallback changed, void Function(String to) open) {
    tap.onTap = () => open(to);
    focus
      ..onKeyEvent = (_, event) {
        if (event.logicalKey != LogicalKeyboardKey.enter && event.logicalKey != LogicalKeyboardKey.numpadEnter) {
          return KeyEventResult.ignored;
        }
        // A key that is held is one press.
        if (event is KeyDownEvent) open(to);
        return KeyEventResult.handled;
      }
      ..addListener(changed);
  }

  final String to;
  final tap = TapGestureRecognizer();
  final focus = FocusNode(debugLabel: 'a link in a message');

  bool get hasRing => showsRing(focus);

  void dispose() {
    tap.dispose();
    focus.dispose();
  }
}

class _WordsState extends State<_Words> {
  var _ways = <_Way>[];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _find();
  }

  @override
  void didUpdateWidget(_Words old) {
    super.didUpdateWidget(old);
    if (!identical(old.pieces, widget.pieces)) _find();
  }

  /// One [_Way] for each link that can be followed. One that is still there keeps its focus.
  void _find() {
    final home = ClientScope.of(context).home;
    final before = _ways;
    final links = [
      for (final piece in widget.pieces)
        if (piece case Link(:final to) when !leadsHome(to, home)) to,
    ];
    _ways = [
      for (final (i, to) in links.indexed)
        i < before.length && before[i].to == to ? before[i] : _Way(to, _focusMoved, _open),
    ];
    for (final way in before) {
      if (!_ways.contains(way)) way.dispose();
    }
  }

  void _focusMoved() => setState(() {});
  void _open(String to) => ThisDevice.of(context).open(to);

  @override
  void dispose() {
    for (final way in _ways) {
      way.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final plain = [
      for (final piece in widget.pieces)
        switch (piece) {
          Run(:final text) => text,
          Link(:final words) || Lost(:final words) => [for (final run in words) run.text].join(),
        },
    ].join();
    final parts = _Parts(
      mixed: _mayReorder.hasMatch(plain),
      support: talk.support,
      code: TextStyles.code.copyWith(color: context.fold.color.brand),
    );
    if (widget.number case final number?) {
      parts.app(
        TextSpan(
          text: '$number ',
          style: TextStyle(color: talk.support),
        ),
      );
    }
    final home = ClientScope.of(context).home;
    var way = 0;
    for (final piece in widget.pieces) {
      switch (piece) {
        case Run():
          parts.run(piece);
        case Link(:final to):
          parts.link(piece, leadsHome(to, home) ? null : _ways[way++]);
        case Lost(:final words):
          words.forEach(parts.run);
          parts.app(
            TextSpan(
              text: ' (${t.conversation.picture.lost})',
              style: TextStyle(color: talk.support),
            ),
          );
      }
    }
    final children = parts.end();
    final style = DefaultTextStyle.of(context).style.merge(widget.style);
    return _Rings(
      ring: parts.ringed,
      ringColor: context.fold.color.focus,
      child: RichText(
        text: TextSpan(
          style: widget.bold ? style.merge(const TextStyle(fontWeight: FontWeight.w600)) : style,
          children: [
            ...children,
            if (widget.after case final after?) ...[
              const TextSpan(text: '\u2002'),
              WidgetSpan(
                alignment: PlaceholderAlignment.baseline,
                baseline: TextBaseline.alphabetic,
                // What is in a line grows with its text already.
                child: MediaQuery.withNoTextScaling(child: SelectionContainer.disabled(child: after)),
              ),
            ],
          ],
        ),
        textDirection: directionOf(plain) ?? Directionality.of(context),
        textAlign: switch (widget.align) {
          CellAlign.center => TextAlign.center,
          CellAlign.end => TextAlign.end,
          _ => TextAlign.start,
        },
        textScaler: MediaQuery.textScalerOf(context),
        selectionRegistrar: SelectionContainer.maybeOf(context),
        selectionColor: DefaultSelectionStyle.of(context).selectionColor ?? DefaultSelectionStyle.defaultColor,
      ),
    );
  }
}

/// What can change the order of the letters around it: a letter written from the right, and the characters that say it.
final _mayReorder = RegExp(
  r'[\u0590-\u08FF\u200E\u200F\u202A-\u202E\u2066-\u2069\uFB1D-\uFDFF\uFE70-\uFEFC\u{10800}-\u{10FFF}\u{1E800}-\u{1EFFF}]',
  unicode: true,
);

/// Puts the spans of a text together, and notes where its codes and the ring of the focus are.
class _Parts {
  _Parts({required this.mixed, required this.support, required this.code});

  /// Some of the text may change the order of what is around it. Then each piece is an isolate, so that it reaches no
  /// other piece and nothing of the app's. In every other text the isolates would only go along when it is copied.
  final bool mixed;
  final Color support;
  final TextStyle code;

  final _spans = <InlineSpan>[];
  final ringed = <TextRange>[];
  int _length = 0;

  void _add(InlineSpan span, int length) {
    _spans.add(span);
    _length += length;
  }

  void app(TextSpan span) => _add(span, span.text!.length);

  static String _isolate(String text, String how) =>
      // A line that ends, ends every isolate.
      text.split('\n').map((line) => line.isEmpty ? line : '$how$line\u2069').join('\n');

  void run(Run run, {_Way? way, bool underlined = false}) {
    final said = closed(run.text);
    // From the left in a code, and from its first letter in the others.
    final text = mixed ? _isolate(said, run.code ? '\u2066' : '\u2068') : said;
    _add(
      TextSpan(
        text: text,
        recognizer: way?.tap,
        mouseCursor: way == null ? MouseCursor.defer : SystemMouseCursors.click,
        style: TextStyle(
          color: run.code ? code.color : null,
          fontWeight: run.bold ? FontWeight.w600 : null,
          fontStyle: run.italic ? FontStyle.italic : null,
          fontFamily: run.code ? code.fontFamily : null,
          fontSize: run.code ? code.fontSize : null,
          letterSpacing: run.code ? code.letterSpacing : null,
          decoration: TextDecoration.combine([
            if (run.struck) TextDecoration.lineThrough,
            if (underlined) TextDecoration.underline,
          ]),
        ),
      ),
      text.length,
    );
  }

  /// A link, with its whole address in sight before it is followed. With no [way] it is only text.
  void link(Link link, _Way? way) {
    final (:words, :address, :far) = linkShown(link);
    if (far) {
      words!.forEach(run);
      _add(const TextSpan(text: ' '), 1);
    }
    if (way != null) {
      // Where the focus is, for the keyboard: of no size, right before the link.
      _add(
        WidgetSpan(
          child: Focus(focusNode: way.focus, includeSemantics: false, child: const SizedBox.shrink()),
        ),
        1,
      );
    }
    final from = _length;
    final beside = words != null;
    if (beside && !far) {
      for (final word in words) {
        run(word, way: way, underlined: way != null);
      }
      _add(TextSpan(text: ' ', recognizer: way?.tap), 1);
    }
    final shown = beside ? '($address)' : address;
    _add(
      TextSpan(
        text: mixed ? _isolate(shown, '\u2066') : shown,
        recognizer: way?.tap,
        mouseCursor: way == null ? MouseCursor.defer : SystemMouseCursors.click,
        style: TextStyle(color: beside ? support : null, decoration: way == null ? null : TextDecoration.underline),
      ),
      shown.length + (mixed ? 2 : 0),
    );
    if (way != null && way.hasRing) ringed.add(TextRange(start: from, end: _length));
  }

  List<InlineSpan> end() => _spans;
}

/// Draws around its text the ring of the focus.
class _Rings extends SingleChildRenderObjectWidget {
  const _Rings({required this.ring, required this.ringColor, required RichText super.child});
  final List<TextRange> ring;
  final Color ringColor;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderRings(this);
  @override
  void updateRenderObject(BuildContext context, covariant RenderObject renderObject) =>
      (renderObject as _RenderRings).look = this;
}

class _RenderRings extends RenderProxyBox {
  _RenderRings(this._look);
  _Rings _look;
  set look(_Rings look) {
    _look = look;
    markNeedsPaint();
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    super.paint(context, offset);
    final ring = Paint()
      ..color = _look.ringColor
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    final text = child! as RenderParagraph;
    for (final TextRange(:start, :end) in _look.ring) {
      for (final box in text.getBoxesForSelection(TextSelection(baseOffset: start, extentOffset: end))) {
        final around = box.toRect().shift(offset);
        context.canvas.drawRRect(
          RRect.fromLTRBR(
            around.left - 2,
            around.top - 1,
            around.right + 2,
            around.bottom + 1,
            const Radius.circular(5),
          ),
          ring,
        );
      }
    }
  }
}
