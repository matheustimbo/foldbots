import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/allowed.dart';
import '../routes/route.dart';
import '../routes/router.dart';
import '../screens/deferred.dart';
import '../screens/home/home_list.dart';
import '../screens/home/home_screen.dart';
import '../screens/table.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../ui/back_arrow.dart';
import '../ui/carry.dart';
import '../ui/haptics.dart';
import '../ui/menu.dart';
import '../ui/peek.dart';
import 'above_keyboard.dart';
import 'layout.dart';
import 'over_pages.dart';
import 'page_turn.dart';
import 'swipe_back.dart';

enum _Part { list, page, panel, rail }

/// The space on screen: the list, what it opens, and the panel, each where the width of the window puts
/// it. The three are the same widgets at every width, so a device that opens or closes keeps the page
/// and its text.
class Shell extends StatefulWidget {
  const Shell({super.key});

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> with WidgetsBindingObserver, TickerProviderStateMixin {
  late final AppRouter _router = RouterScope.of(context);
  final _placeHere = FocusNode(debugLabel: 'the places');
  final _carry = GlobalKey<CarryLayerState>(debugLabel: 'the faces on their way');
  late final _turn = PageTurn(this);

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

  /// The page on screen.
  AppRoute? _shown;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _router.addListener(_moved);
    _router.hasOpen.addListener(_tellSystem);
    _tellSystem();
    // Let the browser paint the list before competing for CPU with the other pages' WebAssembly.
    unawaited(
      WidgetsBinding.instance.waitUntilFirstFrameRasterized.then((_) {
        if (mounted) Part.prefetch(besideTheList);
      }),
    );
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
    _turn.dispose();
    super.dispose();
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(_finishTurn);

  Size? _window;

  @override
  void didChangeMetrics() {
    final size = View.of(context).physicalSize;
    if (_window != null && size != _window && _turn.isOn) _finishTurn();
    _window = size;
  }

  /// What was on its way is there at once.
  void _finishTurn() {
    if (!_turn.isOn) return;
    _turn.stop();
    _list.currentState?.moves.stop();
    _covered.value = pageOf(_allowed(_router.value)) != null;
  }

  void _moved() {
    // A page that a finger took away is out of sight already.
    final wasDragged = _below.value != null;
    _covered.value = false;
    if (_swipe != null) _endDrag();
    _tellSystem();
    final (from, to) = (_shown, _allowed(_router.value));
    if (from != null && from != to) _turnTo(from, to, wasDragged: wasDragged);
    setState(() {});
  }

  /// The page changes from [from] to [to]. It is done already, and this is only seen.
  void _turnTo(AppRoute from, AppRoute to, {required bool wasDragged}) {
    final list = _list.currentState;
    list?.moves.stop();
    final beside = context.shellWidth.beside;
    final pressed = to is TalkRoute ? list?.takePressed(to.channelId) : null;
    _turn.stop();
    if (beside || wasDragged || Motion.isReduced(context)) {
      if (!beside) return;
    } else {
      final isBack =
          to == from.parent ||
          to == FixedRoute.home ||
          (from == FixedRoute.look && to is TalkRoute) ||
          ((from.isTasks || from.isRoutines) && to is TalkRoute && !_router.isForward);
      if (pageOf(to) != null && !isBack) {
        final shell = context.findRenderObject()! as RenderBox;
        final row = pressed?.from.shift(-shell.localToGlobal(Offset.zero));
        if (pressed != null) list!.moves.part(pressed.from);
        _turn.comes(
          over: pageOf(from) == null ? null : from,
          outOf: row,
          then: () {
            _covered.value = true;
            _list.currentState?.moves.stop();
          },
        );
      } else if (pageOf(from) != null) {
        _turn.goes(from, then: () => _covered.value = pageOf(to) != null);
      }
    }
    final (left, there) = (_faceOf(from), _faceOf(to));
    final id = there?.id ?? left?.id;
    if (id == null || (left != null && there != null && left.id != there.id)) return;
    // Beside the list no face leaves it.
    if (beside && (left == null || there == null)) return;
    const inList = [FacePlace.row, FacePlace.favorite];
    final origin = [?pressed?.place ?? _origin, ...inList];
    if (pressed != null) _origin = pressed.place;
    _carry.currentState?.carry(
      id,
      from: _carry.currentState?.rectOf(id, left == null ? origin : left.places),
      places: there == null ? origin : there.places,
      time: left == null
          ? Motion.carry
          : there == null
          ? Motion.carryBack
          : Motion.carryForm,
    );
  }

  /// Where in the list the conversation was opened from.
  FacePlace? _origin;

  /// The face that the page of [route] is about, and where on it that may stand.
  ({Object id, List<FacePlace> places})? _faceOf(AppRoute route) => switch (route) {
    TalkRoute(:final channelId) => switch (talkIn(ClientScope.of(context).state, channelId)) {
      null => null,
      final channel => switch (directBot(ClientScope.of(context).state, channel)) {
        null => null,
        final bot => (id: bot.botId.value, places: const [FacePlace.profile, FacePlace.head]),
      },
    },
    EditBotRoute(:final part, :final botId) => (
      id: botId.value,
      places: [part == EditPart.all ? FacePlace.form : FacePlace.part],
    ),
    _ => null,
  };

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
    tapBack(context);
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
      case FixedRoute.devices || FixedRoute.look || FixedRoute.update || TaskRoute() || RoutineRoute() when beside:
        _router.go(FixedRoute.home, beside: true);
        WidgetsBinding.instance.addPostFrameCallback((_) => _placeHere.requestFocus());
      case FixedRoute.settings || TasksRoute() || RoutinesRoute():
        _router.up();
        // What has the focus in the settings goes with them.
        WidgetsBinding.instance.addPostFrameCallback((_) => _placeHere.requestFocus());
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

  /// [page] in its place. One that is only seen, below another or on its way out, takes no focus and does nothing.
  Widget _page(AppRoute route, Widget page, {required bool isMain}) => IgnorePointer(
    key: ValueKey(route),
    ignoring: !isMain,
    child: ExcludeSemantics(
      excluding: !isMain,
      child: _turn.around(
        route,
        isMain: isMain,
        child: _layer(
          isBelow: !isMain && _turn.leaving != route,
          Builder(
            builder: (context) => ColoredBox(
              color: context.talk.background,
              child: AboveKeyboard(
                child: ExcludeFocus(
                  excluding: !isMain,
                  child: Peek(isPeeked: !isMain, child: _swipe == null ? page : _scrolled.at(route, page)),
                ),
              ),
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
    final place = ListPlace.of(route);
    final talk = width == ShellWidth.three && route is TalkRoute ? route : null;
    if (_swipe != null) _checkDrag(route, width);
    final aloud = place == ListPlace.bots && (width.beside || page == null || route is TalkRoute);
    if (route != _shown) {
      _shown = route;
      // A channel that vanished while opening leaves no turn or veil behind.
      if (page == null && _turn.isOn && _turn.leaving == null) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) _finishTurn();
        });
      }
      // Nothing turns to it, as when the app opens here: it hides the list from the next frame on.
      if (page != null && !_turn.isOn) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted && !_turn.isOn && _below.value == null) _covered.value = true;
        });
      }
    }
    return Stack(
      fit: StackFit.expand,
      children: [
        MenuLayer(
          child: CarryLayer(
            key: _carry,
            child: _draggable(
              context,
              _BesideRail(
                layout: width,
                hasPanel: talk != null,
                rail: placesRail(focusNode: _placeHere, open: (channelId) => _list.currentState?.open(channelId)),
                children: [
                  LayoutId(
                    id: _Part.list,
                    child: _layer(
                      isBelow: true,
                      ValueListenableBuilder(
                        valueListenable: _covered,
                        child: _turn.ofList(
                          color: context.fold.color.listBackground,
                          child: _ListSide(list: _list, place: place, placeHere: _placeHere),
                        ),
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
                  LayoutId(
                    id: _Part.page,
                    child: FocusTraversalGroup(
                      child: ListenableBuilder(
                        listenable: Listenable.merge([_turn, _below]),
                        builder: (context, _) => page == null && width.beside
                            ? emptySide(beside: place)
                            : Stack(
                                key: _pages,
                                fit: StackFit.expand,
                                children: [
                                  for (final other in {?_below.value, ?_turn.under})
                                    if (other != route)
                                      if (pageOf(other) case final below?) _page(other, below, isMain: false),
                                  if (page != null) _page(route, page, isMain: true),
                                  if (_turn.leaving case final gone? when gone != route)
                                    if (pageOf(gone) case final page?) _page(gone, page, isMain: false),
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
        ),
        Positioned(left: 0, top: 0, child: noticesAloud(shown: aloud)),
        Positioned(left: 0, top: 0, child: routineWatch()),
      ],
    );
  }
}

/// The list, or what stands in its place. The list stays under them as it was.
class _ListSide extends StatelessWidget {
  const _ListSide({required this.list, required this.place, required this.placeHere});
  final GlobalKey<HomeListState> list;
  final ListPlace place;
  final FocusNode placeHere;

  @override
  Widget build(BuildContext context) => FocusTraversalGroup(
    child: Stack(
      fit: StackFit.expand,
      children: [
        Offstage(
          offstage: place != ListPlace.bots,
          child: TickerMode(
            enabled: place == ListPlace.bots,
            child: ExcludeFocus(
              excluding: place != ListPlace.bots,
              child: HomeScreen(
                list: list,
                placesNode: placeHere,
                open: (channelId) => list.currentState?.open(channelId),
              ),
            ),
          ),
        ),
        if (place == ListPlace.settings) settingsPage(),
        if (place == ListPlace.tasks) tasksPage(),
        if (place == ListPlace.routines) routinesPage(),
      ],
    ),
  );
}

/// The bar of the places where there is room for it, and the rest of the shell beside it. The rest gives room to the names
/// in the bar as they come.
class _BesideRail extends StatelessWidget {
  const _BesideRail({required this.layout, required this.hasPanel, required this.rail, required this.children});
  final ShellWidth layout;
  final bool hasPanel;
  final Widget rail;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final hasRail = context.hasRail;
    final color = context.fold.color;
    final all = [
      ...children,
      if (hasRail)
        LayoutId(
          id: _Part.rail,
          child: MediaQuery(
            data: media,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: color.listBackground,
                border: Border(
                  right: BorderSide(color: color.divider, width: Sizes.border),
                ),
              ),
              child: FocusTraversalGroup(child: rail),
            ),
          ),
        ),
    ];
    final bar = !hasRail ? 0.0 : media.padding.left + context.railWidth;
    return MediaQuery(
      data: hasRail ? media.removePadding(removeLeft: true) : media,
      child: TweenAnimationBuilder(
        tween: Tween(end: bar),
        duration: Motion.of(context, Motion.grow),
        curve: Curves.easeOutCubic,
        builder: (context, bar, _) => CustomMultiChildLayout(
          delegate: _ShellLayout(layout, hasPanel: hasPanel, bar: bar),
          children: all,
        ),
      ),
    );
  }
}

class _ShellLayout extends MultiChildLayoutDelegate {
  _ShellLayout(this.width, {required this.hasPanel, required this.bar});
  final ShellWidth width;
  final bool hasPanel;

  /// How wide the bar of the places is.
  final double bar;

  @override
  void performLayout(Size size) {
    final list = listWidth(width, size.width - bar);
    final panel = hasPanel ? Sizes.panel : 0.0;
    void place(_Part part, double left, double width) {
      if (!hasChild(part)) return;
      layoutChild(part, BoxConstraints.tight(Size(width, size.height)));
      positionChild(part, Offset(left, 0));
    }

    place(_Part.rail, 0, bar);
    place(_Part.list, bar, list);
    if (width == ShellWidth.phone) {
      place(_Part.page, 0, size.width);
    } else {
      place(_Part.page, bar + list, size.width - bar - list - panel);
    }
    place(_Part.panel, size.width - panel, panel);
  }

  @override
  bool shouldRelayout(_ShellLayout old) => old.width != width || old.hasPanel != hasPanel || old.bar != bar;
}
