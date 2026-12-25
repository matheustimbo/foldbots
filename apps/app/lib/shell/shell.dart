import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../routes/allowed.dart';
import '../routes/route.dart';
import '../routes/router.dart';
import '../screens/deferred.dart';
import '../screens/home/home_list.dart';
import '../screens/home/home_screen.dart';
import '../screens/table.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../ui/menu.dart';
import '../ui/page_frame.dart';
import '../ui/peek.dart';
import '../words/words.dart';
import 'above_keyboard.dart';
import 'empty_side.dart';
import 'layout.dart';
import 'notices.dart';
import 'over_pages.dart';
import 'places.dart';
import 'swipe_back.dart';

enum _Part { list, page, panel }

/// The space on screen: the list, what it opens, and the panel, each where the width of the window puts
/// it. The three are the same widgets at every width, so a device that opens or closes keeps the page
/// and its text.
class Shell extends StatefulWidget {
  const Shell({super.key});

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> with WidgetsBindingObserver, SingleTickerProviderStateMixin {
  late final AppRouter _router = RouterScope.of(context);
  final _placeHere = FocusNode(debugLabel: 'the open place');

  final _list = GlobalKey<HomeListState>(debugLabel: 'the list');

  /// On a phone, the page is in its place and hides the list.
  final _covered = ValueNotifier(false);

  /// Null: no page goes back under a finger here.
  late final _swipe = SwipeBack.isHere
      ? SwipeBack(this, mayBegin: _mayDrag, onBegin: _drags, onBack: _dragged, onStays: _stays)
      : null;
  late final _scrolled = PagePlaces();
  final _pages = GlobalKey(debugLabel: 'the page, over the one it goes back to');

  /// While a finger drags a page back, where that leads.
  final _below = ValueNotifier<AppRoute?>(null);
  AppRoute? _dragsFrom;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _router.addListener(_moved);
    _router.hasOpen.addListener(_tellSystem);
    _tellSystem();
    WidgetsBinding.instance.addPostFrameCallback((_) => Part.prefetch(besideTheList));
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _router.removeListener(_moved);
    _router.hasOpen.removeListener(_tellSystem);
    _placeHere.dispose();
    _covered.dispose();
    _below.dispose();
    _swipe?.dispose();
    super.dispose();
  }

  void _moved() {
    _covered.value = false;
    if (_swipe != null) _endDrag();
    _tellSystem();
    setState(() {});
  }

  /// The page goes back by nothing else than its arrow.
  VoidCallback? get _arrow {
    Element? page;
    _pages.currentContext?.visitChildElements((last) => page = last);
    return page == null ? null : BackArrow.under(page!);
  }

  AppRoute _allowed(AppRoute route) => allowed(ClientScope.of(context).state, route);

  bool _mayDrag() => !context.shellWidth.beside && _covered.value && !_router.hasOpen.value && _arrow != null;

  bool _drags() {
    final from = _allowed(_router.value);
    final to = _allowed(_router.above);
    if (!_mayDrag() || to == from) return false;
    _dragsFrom = from;
    _below.value = to;
    if (pageOf(to) == null) _covered.value = false;
    return true;
  }

  bool _dragged() {
    final to = _below.value;
    _arrow?.call();
    // The router told of it, and the drag ended there.
    if (_below.value != null) return false;
    // The page that was below is in its place already.
    if (_allowed(_router.value) == to && pageOf(to!) != null) _covered.value = true;
    return true;
  }

  void _stays() {
    _below.value = null;
    _covered.value = true;
  }

  void _endDrag() {
    _below.value = null;
    _swipe!.reset();
    final kept = <AppRoute>{};
    for (var route = _router.value; kept.add(route); route = route.parent) {}
    _scrolled.keepOnly(kept);
  }

  /// The page that a finger drags is not on screen any more, or the list is beside it now.
  void _checkDrag(AppRoute route, ShellWidth width) {
    if (_below.value == null || (route == _dragsFrom && !width.beside)) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _below.value == null) return;
      _swipe!.reset();
      _stays();
    });
  }

  /// Android asks before it shows the app going away under the finger.
  void _tellSystem() =>
      unawaited(SystemNavigator.setFrameworkHandlesBack(_router.value != FixedRoute.home || _router.hasOpen.value));

  /// The device's back. False: the app has nowhere to go back to, and the system takes it away.
  @override
  Future<bool> didPopRoute() async {
    if (_router.closeTop()) return true;
    if (_router.value == FixedRoute.home) return false;
    _router.up();
    return true;
  }

  /// Escape goes back, as far as it goes. What is open over a page closes before it.
  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event.logicalKey != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
    if (event is! KeyDownEvent) return KeyEventResult.handled;
    if (_router.closeTop()) return KeyEventResult.handled;
    final beside = context.shellWidth.beside;
    switch (_router.value) {
      case FixedRoute.home:
        return KeyEventResult.ignored;
      case FixedRoute.devices || FixedRoute.look || FixedRoute.update when beside:
        _placeHere.requestFocus();
        _router.go(FixedRoute.home, beside: true);
      case FixedRoute.settings:
        // The place stays on screen when the settings go, and what has the focus in them does not.
        _placeHere.requestFocus();
        _router.up();
      case TalkRoute() when beside && (_list.currentState?.focusOpenRow() ?? false):
        // From the conversation to its row first, and only from there does it close.
        break;
      default:
        _router.up();
    }
    return KeyEventResult.handled;
  }

  Widget _draggable(BuildContext context, Widget child) =>
      _swipe?.around(reduced: Motion.isReduced(context), child: child) ?? child;

  Widget _layer(Widget child, {required bool isBelow}) => _swipe?.layer(isBelow: isBelow, child: child) ?? child;

  /// [page] in its place. One that is only seen below another takes no focus from it, and does nothing yet.
  Widget _page(AppRoute route, Widget page, {required bool slides, bool isBelow = false}) => _SlidesIn(
    key: ValueKey(route),
    slides: slides,
    onThere: () {
      if (!isBelow) _covered.value = true;
    },
    child: _layer(
      isBelow: isBelow,
      Builder(
        builder: (context) => ColoredBox(
          color: context.talk.background,
          child: AboveKeyboard(
            child: _swipe == null
                ? page
                : ExcludeFocus(
                    excluding: isBelow,
                    child: Peek(isPeeked: isBelow, child: _scrolled.at(route, page)),
                  ),
          ),
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) => OverPages(
    child: Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: _key,
      child: Select((state) => allowed(state, _router.value), builder: (context, route, _) => _body(context, route)),
    ),
  );

  Widget _body(BuildContext context, AppRoute route) {
    final width = context.shellWidth;
    final page = pageOf(route);
    final inSettings = route.isSettings;
    final talk = width == ShellWidth.three && route is TalkRoute ? route : null;
    if (_swipe != null) _checkDrag(route, width);
    final aloud = !inSettings && (width.beside || page == null || route is TalkRoute);
    return Stack(
      fit: StackFit.expand,
      children: [
        MenuLayer(
          beside: width.beside,
          child: _draggable(
            context,
            CustomMultiChildLayout(
              delegate: _ShellLayout(width, hasPanel: talk != null),
              children: [
                LayoutId(
                  id: _Part.list,
                  child: _layer(
                    isBelow: true,
                    ValueListenableBuilder(
                      valueListenable: _covered,
                      child: _ListSide(list: _list, inSettings: inSettings, placeHere: _placeHere, router: _router),
                      builder: (context, covered, child) {
                        final hidden = covered && !width.beside && page != null;
                        // It keeps its place and what is open in it, and costs nothing while it is hidden.
                        return Offstage(
                          offstage: hidden,
                          child: TickerMode(
                            enabled: !hidden,
                            child: ExcludeFocus(excluding: !width.beside && page != null, child: child!),
                          ),
                        );
                      },
                    ),
                  ),
                ),
                if (width.beside || page != null)
                  LayoutId(
                    id: _Part.page,
                    child: FocusTraversalGroup(
                      child: page == null
                          ? inSettings
                                ? SideGround(
                                    child: Text(
                                      t.settings.choose,
                                      style: TextStyles.emptySide.copyWith(color: context.fold.color.hint),
                                    ),
                                  )
                                : const EmptySide()
                          : _swipe == null
                          ? _page(route, page, slides: !width.beside)
                          : ValueListenableBuilder(
                              valueListenable: _below,
                              child: _page(route, page, slides: !width.beside),
                              builder: (_, below, child) => Stack(
                                key: _pages,
                                fit: StackFit.expand,
                                children: [
                                  if (below != null && below != route)
                                    if (pageOf(below) case final page?)
                                      _page(below, page, slides: false, isBelow: true),
                                  child!,
                                ],
                              ),
                            ),
                    ),
                  ),
                if (talk != null) LayoutId(id: _Part.panel, child: panelOf(talk.channelId)),
              ],
            ),
          ),
        ),
        Positioned(left: 0, top: 0, child: NoticesAloud(shown: aloud)),
      ],
    );
  }
}

/// The list or the settings, with the places. The list stays under the settings as it was.
class _ListSide extends StatelessWidget {
  const _ListSide({required this.list, required this.inSettings, required this.placeHere, required this.router});
  final GlobalKey<HomeListState> list;
  final bool inSettings;
  final FocusNode placeHere;
  final AppRouter router;

  @override
  Widget build(BuildContext context) {
    final width = context.shellWidth;
    final beside = width.beside;
    final places = Places(
      here: inSettings ? PlaceName.settings : PlaceName.bots,
      focusHere: placeHere,
      bots: () => router.toBots(beside: beside),
      settings: () => router.toSettings(beside: beside),
    );
    return FocusTraversalGroup(
      child: LayoutBuilder(
        builder: (context, box) => Stack(
          fit: StackFit.expand,
          children: [
            Offstage(
              offstage: inSettings,
              child: TickerMode(
                enabled: !inSettings,
                child: ExcludeFocus(
                  excluding: inSettings,
                  child: HomeScreen(list: list),
                ),
              ),
            ),
            if (inSettings) settingsPage(),
            if (width.placesAside)
              Positioned(
                left: 0,
                top: topBarHeight(context),
                bottom: 0,
                width: Sizes.menuSide + MediaQuery.paddingOf(context).left,
                child: places,
              )
            else
              Positioned(left: 0, right: 0, bottom: 0, height: placesFootHeight(context, box.maxWidth), child: places),
          ],
        ),
      ),
    );
  }
}

class _ShellLayout extends MultiChildLayoutDelegate {
  _ShellLayout(this.width, {required this.hasPanel});
  final ShellWidth width;
  final bool hasPanel;

  @override
  void performLayout(Size size) {
    final list = switch (width) {
      ShellWidth.phone => size.width,
      // Two equal halves, with nothing across the fold of the device between them.
      ShellWidth.halves => size.width / 2,
      _ => Sizes.menuSide + Sizes.list,
    };
    final panel = hasPanel ? Sizes.panel : 0.0;
    void place(_Part part, double left, double width) {
      if (!hasChild(part)) return;
      layoutChild(part, BoxConstraints.tight(Size(width, size.height)));
      positionChild(part, Offset(left, 0));
    }

    place(_Part.list, 0, list);
    if (width == ShellWidth.phone) {
      place(_Part.page, 0, size.width);
    } else {
      place(_Part.page, list, size.width - list - panel);
    }
    place(_Part.panel, size.width - panel, panel);
  }

  @override
  bool shouldRelayout(_ShellLayout old) => old.width != width || old.hasPanel != hasPanel;
}

/// A page comes over the list from the side, on a phone.
class _SlidesIn extends StatefulWidget {
  const _SlidesIn({required this.slides, required this.onThere, required this.child, super.key});
  final bool slides;
  final VoidCallback onThere;
  final Widget child;

  @override
  State<_SlidesIn> createState() => _SlidesInState();
}

class _SlidesInState extends State<_SlidesIn> with SingleTickerProviderStateMixin {
  late final _controller = AnimationController(vsync: this, duration: Motion.page);
  late final _offset = _controller
      .drive(CurveTween(curve: Motion.pageCurve))
      .drive(Tween(begin: const Offset(1, 0), end: Offset.zero));
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    if (!widget.slides || Motion.isReduced(context)) {
      _controller.value = 1;
      // The list goes from under it after this frame, which is being built.
      WidgetsBinding.instance.addPostFrameCallback((_) => _there());
    } else {
      unawaited(_controller.forward().then((_) => _there()));
    }
  }

  void _there() {
    if (mounted) widget.onThere();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SlideTransition(position: _offset, child: widget.child);
}
