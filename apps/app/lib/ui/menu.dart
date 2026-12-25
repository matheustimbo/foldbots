import 'dart:async';
import 'dart:math';
import 'dart:ui' show SemanticsRole;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../routes/router.dart';
import '../theme/theme.dart';
import '../words/words.dart';
import 'glass.dart';
import 'icon.dart';
import 'moved.dart';
import 'press.dart';
import 'rows.dart';

/// Between a menu and what opened it, and between it and the edge of the page.
const _gap = 8.0;
const _edge = 12.0;
const _width = 300.0;

/// What opens over [child]: a small menu beside its button, or the drawer of the places at the left. What is behind is
/// out of reach until it closes, and what opened it takes the focus back.
class MenuLayer extends StatefulWidget {
  const MenuLayer({required this.child, super.key});
  final Widget child;

  static MenuLayerState of(BuildContext context) => context.getInheritedWidgetOfExactType<_MenuScope>()!.layer;

  @override
  State<MenuLayer> createState() => MenuLayerState();
}

typedef _Menu = ({FocusNode opener, String label, bool isDrawer, Offset at, WidgetBuilder rows});

class MenuLayerState extends State<MenuLayer> with WidgetsBindingObserver, SingleTickerProviderStateMixin {
  final _sheet = FocusNode(debugLabel: 'the menu', skipTraversal: true);
  final _layer = GlobalKey();
  late final AppRouter _router = RouterScope.of(context);

  /// The last row of a menu comes a little after the menu itself.
  static const _comes = Duration(milliseconds: 340);
  late final _way = AnimationController(vsync: this, duration: _comes);
  _Menu? _menu;

  /// One that closed, on its way out: only a picture.
  _Menu? _gone;
  Rect _opener = Rect.zero;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _router.addListener(leave);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _router.removeListener(leave);
    _way.dispose();
    _sheet.dispose();
    super.dispose();
  }

  /// In a window that changed, what opened it stands elsewhere, or is another button.
  @override
  void didChangeMetrics() {
    if (_gone != null) _dropGone();
    if (_menu == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _menu == null) return;
      _menu!.opener.context?.mounted ?? false ? setState(_measure) : leave();
    });
  }

  @override
  void didChangeAccessibilityFeatures() {
    if (!Motion.isReduced(context)) return;
    _dropGone();
    if (_menu != null) _way.value = 1;
  }

  void _measure() {
    final layer = _layer.currentContext!.findRenderObject()! as RenderBox;
    _opener = _menu!.opener.rect.shift(-layer.localToGlobal(Offset.zero));
  }

  /// A menu beside what opens it, which has [opener]. [at]: from the left and from the foot of that, where there is room.
  void open({
    required FocusNode opener,
    required String label,
    required WidgetBuilder rows,
    Offset at = const Offset(0, _gap),
  }) => _open((opener: opener, label: label, isDrawer: false, at: at, rows: rows));

  /// The drawer at the left, from the top of the page to its foot.
  void openDrawer({required FocusNode opener, required String label, required WidgetBuilder rows}) =>
      _open((opener: opener, label: label, isDrawer: true, at: Offset.zero, rows: rows));

  void _open(_Menu menu) {
    setState(() {
      _gone = null;
      _menu = menu;
      _measure();
    });
    _way.duration = Motion.of(context, menu.isDrawer ? Motion.drawer : _comes);
    if (_way.duration == Duration.zero) {
      _way.value = 1;
    } else {
      // What is still gets its glass.
      unawaited(_way.forward(from: 0).then((_) => mounted ? setState(() {}) : null));
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _menu != null) _sheet.requestFocus();
    });
  }

  /// The menu goes, and the focus goes back to what opened it.
  void close() {
    final opener = _menu?.opener;
    if (opener == null) return;
    _goes();
    // It cannot take the focus while it is out of reach.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (opener.context?.mounted ?? false) opener.requestFocus();
    });
  }

  /// The menu goes, and the focus with it: the owner goes elsewhere, or the page it was over is not there any more.
  void leave() {
    if (_menu != null) _goes();
  }

  void _goes() {
    final menu = _menu!;
    final time = Motion.of(context, menu.isDrawer ? Motion.drawerOut : Motion.menuOut);
    setState(() {
      _menu = null;
      _gone = time == Duration.zero ? null : menu;
    });
    if (_gone == null) return;
    _way.duration = time;
    unawaited(
      _way.forward(from: 0).then((_) {
        if (mounted && _gone == menu) _dropGone();
      }),
    );
  }

  void _dropGone() {
    if (_gone != null) setState(() => _gone = null);
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    final step = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowDown => 1,
      LogicalKeyboardKey.arrowUp => -1,
      LogicalKeyboardKey.tab => HardwareKeyboard.instance.isShiftPressed ? -1 : 1,
      _ => 0,
    };
    if (step == 0) return KeyEventResult.ignored;
    if (event is KeyUpEvent) return KeyEventResult.handled;
    final rows = _sheet.traversalDescendants.toList()..sort((a, b) => a.rect.top.compareTo(b.rect.top));
    if (rows.isEmpty) return KeyEventResult.handled;
    final at = rows.indexWhere((row) => row.hasPrimaryFocus);
    final to = rows[at < 0 && step < 0 ? rows.length - 1 : (at + step) % rows.length]..requestFocus();
    unawaited(Scrollable.ensureVisible(to.context!));
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final (menu, gone) = (_menu, _gone);
    return _MenuScope(
      layer: this,
      child: Stack(
        key: _layer,
        fit: StackFit.expand,
        children: [
          ExcludeFocus(excluding: menu != null, child: widget.child),
          if (gone != null)
            IgnorePointer(
              child: ExcludeFocus(child: ExcludeSemantics(child: _over(context, gone, leaves: true))),
            ),
          if (menu != null)
            BlockSemantics(
              child: Closes(onClose: close, child: _over(context, menu, leaves: false)),
            ),
        ],
      ),
    );
  }

  Widget _over(BuildContext context, _Menu menu, {required bool leaves}) {
    final sheet = Semantics(
      container: true,
      explicitChildNodes: true,
      scopesRoute: true,
      namesRoute: true,
      role: SemanticsRole.dialog,
      label: menu.label,
      child: Focus(
        focusNode: leaves ? null : _sheet,
        onKeyEvent: _key,
        child: menu.isDrawer ? _drawer(context, menu) : _popover(context, menu),
      ),
    );
    return Stack(
      fit: StackFit.expand,
      children: [
        Semantics(
          container: true,
          button: true,
          label: t.create.close,
          onTap: close,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            excludeFromSemantics: true,
            onTap: close,
            child: FadeTransition(
              opacity: _way.drive(leaves ? Tween(begin: 1, end: 0) : CurveTween(curve: const Interval(0, 0.6))),
              child: ColoredBox(color: context.fold.color.veil),
            ),
          ),
        ),
        Flow(
          delegate: menu.isDrawer
              ? _FromSide(_way, leaves: leaves)
              : _FromOpener(_way, _opener, at: menu.at, leaves: leaves, safe: MediaQuery.paddingOf(context)),
          children: [sheet],
        ),
      ],
    );
  }

  Widget _popover(BuildContext context, _Menu menu) {
    const radius = BorderRadius.all(Radius.circular(Sizes.popoverRadius));
    return DecoratedBox(
      decoration: const BoxDecoration(
        borderRadius: radius,
        boxShadow: [
          BoxShadow(color: Color(0x33000000), offset: Offset(0, 10), blurRadius: 40, blurStyle: BlurStyle.outer),
        ],
      ),
      child: Glass(
        radius: radius,
        strength: Glass.menu,
        isStill: _way.isCompleted,
        child: SingleChildScrollView(padding: const EdgeInsets.all(8), child: menu.rows(context)),
      ),
    );
  }

  Widget _drawer(BuildContext context, _Menu menu) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.fold.color.listBackground,
      borderRadius: const BorderRadius.horizontal(right: Radius.circular(23)),
      boxShadow: const [BoxShadow(color: Color(0x33000000), offset: Offset(12, 0), blurRadius: 35)],
    ),
    child: menu.rows(context),
  );
}

class _MenuScope extends InheritedWidget {
  const _MenuScope({required this.layer, required super.child});
  final MenuLayerState layer;

  @override
  bool updateShouldNotify(_MenuScope old) => false;
}

/// The drawer, as tall as the page and most of its width.
class _FromSide extends FlowDelegate {
  _FromSide(this.way, {required this.leaves}) : super(repaint: way);
  final Animation<double> way;
  final bool leaves;

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints page) =>
      BoxConstraints.tight(Size(min(Sizes.drawer, page.maxWidth * 0.83), page.maxHeight));

  @override
  void paintChildren(FlowPaintingContext context) {
    final there = leaves ? 1 - Curves.easeIn.transform(way.value) : Motion.drawerCurve.transform(way.value);
    context.paintChild(0, transform: Matrix4.translationValues((there - 1) * context.getChildSize(0)!.width, 0, 0));
  }

  @override
  bool shouldRepaint(_FromSide old) => old.way != way || old.leaves != leaves;
}

/// A menu, which grows out of the button that opened it, and goes back to it.
class _FromOpener extends FlowDelegate {
  _FromOpener(this.way, this.opener, {required this.at, required this.leaves, required this.safe})
    : super(repaint: way);
  final Animation<double> way;
  final Rect opener;
  final Offset at;
  final bool leaves;
  final EdgeInsets safe;

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints page) {
    final width = min(_width, page.maxWidth - 2 * _edge);
    return BoxConstraints(
      minWidth: width,
      maxWidth: width,
      maxHeight: max(0, page.maxHeight - 2 * _edge - safe.vertical),
    );
  }

  Offset _place(Size page, Size menu) {
    final under = opener.bottom + at.dy;
    final top = under + menu.height > page.height - _edge - safe.bottom ? opener.top - menu.height - _gap : under;
    return Offset(max(_edge, min(opener.left + at.dx, page.width - menu.width - _edge)), max(_edge + safe.top, top));
  }

  @override
  void paintChildren(FlowPaintingContext context) {
    final size = context.getChildSize(0)!;
    final place = _place(context.size, size);
    final (x, y, lower, alpha) = _step();
    final from = Offset(
      (opener.center.dx - place.dx).clamp(15, max(15, size.width - 15)),
      (opener.center.dy - place.dy).clamp(0, size.height),
    );
    context.paintChild(
      0,
      opacity: alpha,
      transform: Matrix4.translationValues(place.dx + from.dx, place.dy + from.dy + lower, 0)
        ..scaleByDouble(x, y, 1, 1)
        ..translateByDouble(-from.dx, -from.dy, 0, 1),
    );
  }

  /// How large it is, how much lower, and how much of it is seen.
  (double, double, double, double) _step() {
    if (leaves) {
      final at = Curves.easeIn.transform(way.value);
      return (1 - 0.16 * at, 1 - 0.2 * at, 6 * at, 1 - at);
    }
    if (way.value == 1) return (1, 1, 0, 1);
    final time = way.value * MenuLayerState._comes.inMilliseconds / Motion.menu.inMilliseconds;
    final at = Motion.menuCurve.transform(min(1, time));
    return (
      along(at, const [(0, 0.72), (0.72, 1.012), (1, 1)]),
      along(at, const [(0, 0.56), (0.72, 1.017), (1, 1)]),
      0,
      along(at, const [(0, 0), (0.72, 1), (1, 1)]),
    );
  }

  @override
  bool shouldRelayout(_FromOpener old) => old.safe != safe;

  @override
  bool shouldRepaint(_FromOpener old) =>
      old.way != way || old.opener != opener || old.at != at || old.leaves != leaves || old.safe != safe;
}

/// One of the things a menu offers. Give them to a [SheetRows.bare].
class MenuRow extends StatelessWidget {
  const MenuRow({
    required this.icon,
    required this.name,
    required this.onPress,
    this.says,
    this.off = false,
    super.key,
  });
  final Pic icon;
  final String name;
  final String? says;

  /// Not in this version. A press says so.
  final bool off;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final way = MenuLayer.of(context)._way;
    final delay = 25 + 18 * min(7, RowPlace.maybeOf(context)?.index ?? 0);
    return Moved(
      listens: way,
      away: (_) {
        final time = way.value * MenuLayerState._comes.inMilliseconds - delay;
        final at = Motion.reveal.transform((time / 180).clamp(0, 1));
        return (by: Offset(0, 6 * (1 - at)), scale: 1, turn: 0, veil: 0);
      },
      child: Press(
        onPress: onPress,
        dim: off,
        radius: const BorderRadius.all(Radius.circular(14)),
        hoverColor: color.wash,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 51),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6),
            child: Row(
              spacing: 13,
              children: [
                PicIcon(icon, size: 21, stroke: 1.75, color: off ? color.hint : color.text),
                Expanded(
                  child: RowWords(name: name, says: says == null ? null : Text(says!), quiet: off),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
