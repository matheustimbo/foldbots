import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';
import 'plate.dart';
import 'press.dart';

/// A sheet of rows, with a line between each two. A line goes away beside a row that has a ground of its own.
///
/// It builds all of them: a list that can be long is a lazy one.
class SheetRows extends StatefulWidget {
  const SheetRows({required this.children, this.under = 10, super.key}) : inCard = false, bare = false;

  /// Across a card, from side to side, between two lines.
  const SheetRows.inCard({required this.children, super.key}) : inCard = true, bare = false, under = 0;

  /// On a ground that is there already, as in a menu.
  const SheetRows.bare({required this.children, super.key}) : inCard = false, bare = true, under = 0;

  /// Each a [SheetRow], a `Fold`, or anything with one in it.
  final List<Widget> children;

  /// The space under it.
  final double under;
  final bool inCard;
  final bool bare;

  @override
  State<SheetRows> createState() => _SheetRowsState();
}

class _SheetRowsState extends State<SheetRows> {
  final _lit = _Lit();

  @override
  void dispose() {
    _lit.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final rows = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, child) in widget.children.indexed)
          RowPlace._(
            key: child.key == null ? null : ValueKey(child.key),
            index: i,
            inCard: widget.inCard,
            lit: _lit,
            child: child,
          ),
      ],
    );
    if (widget.bare) return rows;
    if (widget.inCard) {
      final line = BorderSide(color: context.talk.border, width: Sizes.border);
      return DecoratedBox(
        decoration: BoxDecoration(
          border: Border(top: line, bottom: line),
        ),
        child: rows,
      );
    }
    return Padding(
      padding: EdgeInsets.fromLTRB(Sizes.sheetMargin, 0, Sizes.sheetMargin, widget.under),
      child: ClipRRect(
        borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetRadius)),
        child: ColoredBox(color: context.fold.color.sheet, child: rows),
      ),
    );
  }
}

/// The rows that have a ground of their own now: the one that is open, and the one under the pointer.
class _Lit extends ChangeNotifier {
  final _rows = <int>{};

  bool beside(int row) => _rows.contains(row) || _rows.contains(row - 1);

  void put(int row, {required bool lit}) {
    if (lit ? _rows.add(row) : _rows.remove(row)) notifyListeners();
  }
}

/// Where a row stands in its sheet.
class RowPlace extends InheritedWidget {
  const RowPlace._({required this.index, required this.inCard, required this._lit, required super.child, super.key});
  final int index;
  final bool inCard;
  final _Lit _lit;

  static RowPlace? maybeOf(BuildContext context) => context.dependOnInheritedWidgetOfExactType<RowPlace>();

  @override
  bool updateShouldNotify(RowPlace old) => old.index != index || old.inCard != inCard || old._lit != _lit;
}

/// A row of a sheet: a picture, what it says, and what stands at its end.
class SheetRow extends StatefulWidget {
  const SheetRow({
    required this.face,
    required this.child,
    this.end,
    this.onPress,
    this.label,
    this.selected,
    this.expanded,
    this.focusNode,
    this.faceWidth = 57,
    this.padding = const EdgeInsets.fromLTRB(10, 3, 12, 3),
    this.lineStart = Sizes.rowTextStart,
    this.top = false,
    this.dim = false,
    this.radius = BorderRadius.zero,
    super.key,
  });

  final Widget face;
  final Widget child;
  final Widget? end;

  /// Null: it is only to be read.
  final VoidCallback? onPress;

  /// What a screen reader says instead of the words inside.
  final String? label;

  /// What it opens is beside the list.
  final bool? selected;

  /// It opens and closes what is under it: whether that is open.
  final bool? expanded;
  final FocusNode? focusNode;

  /// The room of [face], with the space after it.
  final double faceWidth;
  final EdgeInsets padding;

  /// Where the line over it starts.
  final double lineStart;

  /// The picture and the end stand at its top, and not in its middle.
  final bool top;

  /// It says why it does nothing.
  final bool dim;
  final BorderRadius radius;

  @override
  State<SheetRow> createState() => _SheetRowState();
}

class _SheetRowState extends State<SheetRow> {
  RowPlace? _place;
  bool _over = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final place = RowPlace.maybeOf(context);
    if (_place case final old? when old.index != place?.index) _put(old, lit: false);
    _place = place;
    _tell();
  }

  @override
  void didUpdateWidget(SheetRow old) {
    super.didUpdateWidget(old);
    if (old.selected != widget.selected) _tell();
  }

  @override
  void deactivate() {
    if (_place case final place?) _put(place, lit: false);
    super.deactivate();
  }

  @override
  void activate() {
    super.activate();
    _tell();
  }

  void _tell() {
    if (_place case final place?) _put(place, lit: _over || (widget.selected ?? false));
  }

  void _put(RowPlace place, {required bool lit}) => place._lit.put(place.index, lit: lit);

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final selected = widget.selected ?? false;
    final aligned = widget.top ? CrossAxisAlignment.start : CrossAxisAlignment.center;
    final inside = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.row),
      child: Padding(
        padding: widget.padding,
        child: Row(
          crossAxisAlignment: aligned,
          children: [
            SizedBox(
              width: widget.faceWidth,
              child: Align(alignment: Alignment.centerLeft, heightFactor: 1, child: widget.face),
            ),
            Expanded(child: widget.child),
            ?widget.end,
          ],
        ),
      ),
    );
    final onPress = widget.onPress;
    final row = onPress == null
        ? inside
        : Press(
            onPress: onPress,
            label: widget.label,
            selected: widget.selected,
            expanded: widget.expanded,
            focusNode: widget.focusNode,
            dim: widget.dim,
            radius: widget.radius,
            color: selected ? context.fold.row(BotPaint.channel).selected : null,
            hoverColor: selected ? null : color.hover,
            onGround: (over) {
              _over = over;
              _tell();
            },
            child: inside,
          );
    final place = _place;
    if (place == null || place.index == 0) return row;
    return CustomPaint(
      foregroundPainter: _Line(place._lit, place.index, color.divider, widget.lineStart, widget.padding.right),
      child: row,
    );
  }
}

/// The line over a row.
class _Line extends CustomPainter {
  _Line(this.lit, this.row, this.color, this.start, this.end) : super(repaint: lit);
  final _Lit lit;
  final int row;
  final Color color;
  final double start;
  final double end;

  @override
  void paint(Canvas canvas, Size size) {
    if (lit.beside(row)) return;
    canvas.drawRect(Rect.fromLTRB(start, 0, size.width - end, Sizes.border), Paint()..color = color);
  }

  @override
  bool? hitTest(Offset position) => false;

  @override
  bool shouldRepaint(_Line old) =>
      old.lit != lit || old.row != row || old.color != color || old.start != start || old.end != end;
}

/// A row with a [Plate], a name and a line under it, as in the settings.
class PlateRow extends StatelessWidget {
  const PlateRow({
    required this.icon,
    required this.name,
    this.says,
    this.onPress,
    this.selected,
    this.focusNode,
    this.arrow = true,
    this.picColor,
    super.key,
  });

  final Pic icon;
  final String name;

  /// Under the name.
  final Widget? says;
  final VoidCallback? onPress;
  final bool? selected;
  final FocusNode? focusNode;

  /// At its end, that it leads somewhere.
  final bool arrow;

  /// Of the picture. Null: as on a page. In the place of the list it is that of the text.
  final Color? picColor;

  @override
  Widget build(BuildContext context) => SheetRow(
    onPress: onPress,
    selected: selected,
    focusNode: focusNode,
    // The plate, in the middle of the room of a face.
    face: Padding(
      padding: const EdgeInsets.only(left: 3),
      child: Plate(icon, ground: selected ?? false ? context.fold.color.sheet : null, color: picColor),
    ),
    end: arrow
        ? Padding(
            padding: const EdgeInsets.only(left: 10),
            child: PicIcon(Pic.chevronRight, size: 18, stroke: 2.2, color: context.fold.color.faint),
          )
        : null,
    child: RowWords(name: name, says: says),
  );
}

/// The name of a row, and what is said of it under that.
class RowWords extends StatelessWidget {
  const RowWords({required this.name, this.says, this.quiet = false, super.key});
  final String name;
  final Widget? says;

  /// It cannot be used now.
  final bool quiet;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(
        name,
        style: quiet
            ? TextStyles.body.copyWith(color: context.talk.support)
            : TextStyles.strong.copyWith(color: context.fold.color.text),
      ),
      if (says case final says?)
        DefaultTextStyle.merge(
          style: TextStyles.hint.copyWith(color: context.fold.color.hintStrong),
          child: says,
        ),
    ],
  );
}
