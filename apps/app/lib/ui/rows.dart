import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'icon.dart';
import 'press.dart';

/// A sheet of rows, with a line between each two. A line goes away beside a row that has a ground of its own.
///
/// It builds all of them: a list that can be long is a lazy one.
class SheetRows extends StatefulWidget {
  const SheetRows({required this.children, this.under = 17, super.key}) : inCard = false, bare = false;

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
      padding: EdgeInsets.only(bottom: widget.under),
      child: WashBox(child: rows),
    );
  }
}

/// The ground of what belongs together on a page.
class WashBox extends StatelessWidget {
  const WashBox({required this.child, super.key});
  final Widget child;

  static const radius = BorderRadius.all(Radius.circular(Sizes.sheetRadius));

  @override
  Widget build(BuildContext context) => ClipRRect(
    borderRadius: radius,
    child: ColoredBox(color: context.fold.color.wash, child: child),
  );
}

/// The rows that have a ground of their own now: the one that is open, and the one under the pointer.
class _Lit extends ChangeNotifier {
  /// Where each stands. By the row and not by its place, which another may have taken.
  final _rows = <Object, int>{};

  bool beside(int place) => _rows.values.any((lit) => lit == place || lit == place - 1);

  /// [place] is null when [row] has no ground of its own.
  void put(Object row, int? place) {
    if (_rows[row] == place) return;
    place == null ? _rows.remove(row) : _rows[row] = place;
    notifyListeners();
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
    this.endWords,
    this.onPress,
    this.label,
    this.selected,
    this.expanded,
    this.checked,
    this.focusNode,
    this.faceWidth = pic,
    this.padding = const EdgeInsets.symmetric(horizontal: side, vertical: 9),
    this.lineStart = side,
    this.top = false,
    this.dim = false,
    this.lights = true,
    this.radius = BorderRadius.zero,
    super.key,
  });

  /// The room at each side.
  static const double side = 15;

  /// The room of an icon, and that of a bot, with the space after them.
  static const double pic = 21 + 12;
  static const double bot = 36 + 12;

  final Widget face;
  final Widget child;
  final Widget? end;

  /// Words at its end, such as when it was last seen. They go under [child] when there is little room for both.
  final Widget? endWords;

  /// Null: it is only to be read.
  final VoidCallback? onPress;

  /// What a screen reader says instead of the words inside.
  final String? label;

  /// What it opens is beside the list.
  final bool? selected;

  /// It opens and closes what is under it: whether that is open.
  final bool? expanded;

  /// It is a box to check, and [end] shows it: whether it is checked.
  final bool? checked;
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

  /// It has a ground of its own under the pointer.
  final bool lights;
  final BorderRadius radius;

  @override
  State<SheetRow> createState() => _SheetRowState();
}

class _SheetRowState extends State<SheetRow> {
  /// A page of 340 less the margins of the sheet, in letters of the size that is usual.
  static const _littleRoom = 340 - 2 * Sizes.formSide;

  RowPlace? _place;
  bool _over = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final place = RowPlace.maybeOf(context);
    if (_place case final old? when old._lit != place?._lit) old._lit.put(this, null);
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
    _place?._lit.put(this, null);
    super.deactivate();
  }

  @override
  void activate() {
    super.activate();
    _tell();
  }

  void _tell() {
    if (_place case final place?) place._lit.put(this, _over || (widget.selected ?? false) ? place.index : null);
  }

  /// What it says, and [words] at its end or under that. The room is that of the whole row.
  Widget _with(Widget words) => LayoutBuilder(
    builder: (context, room) {
      final face = widget.faceWidth + widget.padding.horizontal;
      return room.maxWidth + face <= MediaQuery.textScalerOf(context).scale(_littleRoom)
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [widget.child, words],
            )
          : Row(
              crossAxisAlignment: widget.top ? CrossAxisAlignment.start : CrossAxisAlignment.center,
              children: [
                Expanded(child: widget.child),
                Padding(padding: const EdgeInsets.only(left: 10), child: words),
              ],
            );
    },
  );

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final selected = widget.selected ?? false;
    final aligned = widget.top ? CrossAxisAlignment.start : CrossAxisAlignment.center;
    final inside = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.option),
      child: Padding(
        padding: widget.padding,
        child: Row(
          crossAxisAlignment: aligned,
          children: [
            SizedBox(
              width: widget.faceWidth,
              child: Align(alignment: Alignment.centerLeft, heightFactor: 1, child: widget.face),
            ),
            Expanded(
              child: switch (widget.endWords) {
                null => widget.child,
                final words => _with(words),
              },
            ),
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
            kind: widget.checked == null ? PressKind.button : PressKind.check,
            selected: widget.checked ?? widget.selected,
            expanded: widget.expanded,
            focusNode: widget.focusNode,
            dim: widget.dim,
            radius: widget.radius,
            color: selected ? context.fold.row(BotPaint.channel).selected : null,
            hoverColor: selected || !widget.lights ? null : color.hover,
            onGround: (over) {
              _over = over && widget.lights;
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

/// A row with a [RowPic], a name and a line under it, as in the settings.
class PlateRow extends StatelessWidget {
  const PlateRow({
    required this.icon,
    required this.name,
    this.says,
    this.onPress,
    this.selected,
    this.focusNode,
    this.arrow = true,
    this.aside,
    this.dim = false,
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

  /// A word before the arrow, for something new there.
  final String? aside;

  /// As of a [SheetRow].
  final bool dim;

  @override
  Widget build(BuildContext context) => SheetRow(
    onPress: onPress,
    selected: selected,
    focusNode: focusNode,
    dim: dim,
    face: RowPic(icon),
    end: arrow
        ? Padding(
            padding: EdgeInsets.only(left: aside == null ? 10 : 8),
            child: PicIcon(Pic.chevronRight, size: 17, color: context.talk.support),
          )
        : null,
    endWords: switch (aside) {
      null => null,
      final aside => Text(aside, style: TextStyles.hintStrong.copyWith(color: context.fold.color.question)),
    },
    child: RowWords(name: name, says: says, quiet: dim),
  );
}

/// The picture of a row that is no bot, in the colour of what the page is about.
class RowPic extends StatelessWidget {
  const RowPic(this.pic, {this.color, super.key});
  final Pic pic;
  final Color? color;

  @override
  Widget build(BuildContext context) => PicIcon(pic, size: 21, stroke: 1.75, color: color ?? context.tint);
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
            : TextStyles.body.copyWith(color: context.fold.color.text, fontWeight: FontWeight.w500),
      ),
      if (says case final says?)
        Padding(
          padding: const EdgeInsets.only(top: 2),
          child: DefaultTextStyle.merge(
            style: TextStyles.hint.copyWith(color: context.talk.support),
            child: says,
          ),
        ),
    ],
  );
}
