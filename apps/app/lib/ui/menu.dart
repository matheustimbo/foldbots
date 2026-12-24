import 'dart:async';
import 'dart:math';
import 'dart:ui' show SemanticsRole;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../routes/router.dart';
import '../theme/theme.dart';
import '../words/words.dart';
import 'icon.dart';
import 'plate.dart';
import 'rows.dart';

/// Between a menu and what opened it, and between it and the edge of the page.
const _gap = 8.0;
const _edge = 12.0;
const _width = 340.0;

/// A small menu over [child]: at the foot of a phone, beside what opened it with more room. What is behind is out of
/// reach until it closes, and what opened it takes the focus back.
class MenuLayer extends StatefulWidget {
  const MenuLayer({required this.beside, required this.child, super.key});

  /// There is room beside what opens a menu.
  final bool beside;
  final Widget child;

  static MenuLayerState of(BuildContext context) => context.getInheritedWidgetOfExactType<_MenuScope>()!.layer;

  @override
  State<MenuLayer> createState() => MenuLayerState();
}

typedef _Menu = ({FocusNode opener, String label, bool over, Offset at, WidgetBuilder rows});

class MenuLayerState extends State<MenuLayer> with WidgetsBindingObserver {
  final _sheet = FocusNode(debugLabel: 'the menu', skipTraversal: true);
  final _layer = GlobalKey();
  late final AppRouter _router = RouterScope.of(context);
  _Menu? _menu;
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
    _sheet.dispose();
    super.dispose();
  }

  /// In a window that changed, what opened it stands elsewhere, or is another button.
  @override
  void didChangeMetrics() {
    if (_menu == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _menu == null) return;
      _menu!.opener.context?.mounted ?? false ? setState(_measure) : leave();
    });
  }

  void _measure() {
    final layer = _layer.currentContext!.findRenderObject()! as RenderBox;
    _opener = _menu!.opener.rect.shift(-layer.localToGlobal(Offset.zero));
  }

  /// [over]: what opens it, which has [opener], is at the foot of the page. [at]: from the left and from the foot of
  /// what opens it, with room beside that.
  void open({
    required FocusNode opener,
    required String label,
    required WidgetBuilder rows,
    bool over = false,
    Offset at = const Offset(0, _gap),
  }) {
    setState(() {
      _menu = (opener: opener, label: label, over: over, at: at, rows: rows);
      _measure();
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _menu != null) _sheet.requestFocus();
    });
  }

  /// The menu goes, and the focus goes back to what opened it.
  void close() {
    final opener = _menu?.opener;
    if (opener == null) return;
    setState(() => _menu = null);
    // It cannot take the focus while it is out of reach.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (opener.context?.mounted ?? false) opener.requestFocus();
    });
  }

  /// The menu goes, and the focus with it: the owner goes elsewhere, or the page it was over is not there any more.
  void leave() {
    if (_menu != null) setState(() => _menu = null);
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
    final menu = _menu;
    return _MenuScope(
      layer: this,
      child: Stack(
        key: _layer,
        fit: StackFit.expand,
        children: [
          ExcludeFocus(excluding: menu != null, child: widget.child),
          if (menu != null)
            BlockSemantics(
              child: Closes(onClose: close, child: _over(context, menu)),
            ),
        ],
      ),
    );
  }

  Widget _over(BuildContext context, _Menu menu) {
    final beside = widget.beside;
    final color = context.fold.color;
    final radius = beside
        ? const BorderRadius.all(Radius.circular(16))
        : const BorderRadius.vertical(top: Radius.circular(18));
    final sheet = Semantics(
      container: true,
      explicitChildNodes: true,
      scopesRoute: true,
      namesRoute: true,
      role: SemanticsRole.dialog,
      label: menu.label,
      child: Focus(
        focusNode: _sheet,
        onKeyEvent: _key,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: color.sheet,
            borderRadius: radius,
            boxShadow: beside
                ? [
                    const BoxShadow(color: Color(0x66000000), offset: Offset(0, 14), blurRadius: 40),
                    BoxShadow(color: color.line, spreadRadius: 1),
                  ]
                : null,
          ),
          child: ClipRRect(
            borderRadius: radius,
            child: SingleChildScrollView(
              padding: beside
                  ? const EdgeInsets.all(6)
                  : EdgeInsets.fromLTRB(6, 10, 6, 12 + MediaQuery.paddingOf(context).bottom),
              child: menu.rows(context),
            ),
          ),
        ),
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
            child: beside ? const SizedBox.expand() : ColoredBox(color: color.veil),
          ),
        ),
        CustomSingleChildLayout(
          delegate: beside ? _Beside(_opener, over: menu.over, at: menu.at) : const _AtFoot(),
          child: beside ? sheet : _ComesUp(child: sheet),
        ),
      ],
    );
  }
}

class _MenuScope extends InheritedWidget {
  const _MenuScope({required this.layer, required super.child});
  final MenuLayerState layer;

  @override
  bool updateShouldNotify(_MenuScope old) => false;
}

class _AtFoot extends SingleChildLayoutDelegate {
  const _AtFoot();

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints page) =>
      BoxConstraints(minWidth: page.maxWidth, maxWidth: page.maxWidth, maxHeight: page.maxHeight * 0.86);

  @override
  Offset getPositionForChild(Size page, Size menu) => Offset(0, page.height - menu.height);

  @override
  bool shouldRelayout(_AtFoot old) => false;
}

class _Beside extends SingleChildLayoutDelegate {
  const _Beside(this.opener, {required this.over, required this.at});
  final Rect opener;
  final bool over;
  final Offset at;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints page) {
    final width = min(_width, page.maxWidth - 2 * _edge);
    return BoxConstraints(minWidth: width, maxWidth: width, maxHeight: page.maxHeight - 2 * _edge);
  }

  @override
  Offset getPositionForChild(Size page, Size menu) {
    final under = opener.bottom + at.dy;
    return Offset(
      max(_edge, min(opener.left + at.dx, page.width - menu.width - _edge)),
      over || under + menu.height > page.height - _edge ? max(_edge, opener.top - menu.height - _gap) : under,
    );
  }

  @override
  bool shouldRelayout(_Beside old) => old.opener != opener || old.over != over || old.at != at;
}

/// At the foot of a phone a menu comes from under.
class _ComesUp extends StatelessWidget {
  const _ComesUp({required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder(
    tween: Tween(begin: 0.0, end: 1.0),
    duration: Motion.of(context, Motion.menu),
    curve: Motion.pageCurve,
    builder: (context, there, child) => Opacity(
      opacity: there,
      child: Transform.translate(offset: Offset(0, 40 * (1 - there)), child: child),
    ),
    child: child,
  );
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
  Widget build(BuildContext context) => SheetRow(
    onPress: onPress,
    dim: off,
    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
    lineStart: 67,
    radius: const BorderRadius.all(Radius.circular(12)),
    face: Padding(padding: const EdgeInsets.only(left: 3), child: Plate(icon)),
    child: RowWords(name: name, says: says == null ? null : Text(says!), quiet: off),
  );
}
