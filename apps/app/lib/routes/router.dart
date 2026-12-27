import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'history.dart';
import 'route.dart';

/// Where the app is, and how it goes elsewhere.
final class AppRouter extends ChangeNotifier implements ValueListenable<AppRoute> {
  AppRouter(this._history) : _now = AppRoute.of(_history.hash) {
    _history.listen(_moved);
  }

  final PageHistory _history;
  AppRoute _now;
  AppRoute? _last;

  @override
  AppRoute get value => _now;

  /// Where the app was before. A page gives the focus back by it.
  AppRoute? get last => _last;

  /// On a phone a place is a step, which the device's back undoes. Beside the list it is not: with
  /// [beside], it takes the place of the entry it is on.
  void go(AppRoute to, {required bool beside}) {
    if (beside) {
      _history.replace(to.hash, cameFrom: _history.cameFrom);
    } else {
      _history.push(to.hash, cameFrom: _now.hash);
    }
    _moved();
  }

  bool get _isFromHere =>
      (_now is EditChannelRoute && _history.cameFrom == FixedRoute.home.hash) ||
      (_now.isTasks && AppRoute.of(_history.cameFrom ?? '') is TalkRoute) ||
      (_now == FixedRoute.look && _history.cameFrom != null && _history.cameFrom != FixedRoute.settings.hash);

  /// The app came here from the page before, and did not go back to here.
  bool get isForward => _history.cameFrom == _last?.hash;

  /// Where [up] leads.
  AppRoute get above => _isFromHere ? AppRoute.of(_history.cameFrom!) : _now.parent;

  /// To the place above, or to where the page was opened from.
  void up() {
    if (_isFromHere) {
      _history.back();
    } else {
      upToParent();
    }
  }

  /// To the place above: by the history's own back when that is the entry before this one.
  void upToParent() {
    final above = _now.parent.hash;
    if (_history.cameFrom == above) {
      _history.back();
      return;
    }
    _history.replace(above, cameFrom: _history.cameFrom);
    _moved();
  }

  /// The address names nothing of the space any more.
  void leaveAll() {
    if (_now == FixedRoute.home) return;
    _history.replace(FixedRoute.home.hash, cameFrom: null);
    _moved();
  }

  /// What is open over the page, the newest last. Escape and the device's back close it before they
  /// leave the page.
  final List<(Object?, VoidCallback)> _open = [];

  void opened(VoidCallback close, {Object? tag}) => _changeOpen(() => _open.add((tag, close)));
  void closed(VoidCallback close) => _changeOpen(() => _open.removeWhere((each) => each.$2 == close));

  /// Whether [tag] is the newest thing open over the page.
  bool isTopOpen(Object tag) => _open.isNotEmpty && identical(_open.last.$1, tag);

  /// Whether anything is.
  ValueListenable<bool> get hasOpen => _hasOpen;
  final _hasOpen = ValueNotifier(false);

  void _changeOpen(VoidCallback change) {
    change();
    _hasOpen.value = _open.isNotEmpty;
  }

  /// Closes the newest of what is open over the page. False when nothing is.
  bool closeTop() {
    if (_open.isEmpty) return false;
    _open.last.$2();
    return true;
  }

  void _moved() {
    final now = AppRoute.of(_history.hash);
    if (now == _now) return;
    _last = _now;
    _now = now;
    notifyListeners();
  }
}

/// Gives the router to what is under it. Reading it does not subscribe: a widget that shows where the
/// app is listens to the router itself.
class RouterScope extends InheritedWidget {
  const RouterScope({required this.router, required super.child, super.key});
  final AppRouter router;

  static AppRouter of(BuildContext context) => context.getInheritedWidgetOfExactType<RouterScope>()!.router;

  @override
  bool updateShouldNotify(RouterScope old) => old.router != router;
}

/// While it is on screen, Escape and the device's back call [onClose] and not the page's own way back.
class Closes extends StatefulWidget {
  const Closes({required this.onClose, required this.child, this.tag, super.key});
  final VoidCallback onClose;
  final Object? tag;
  final Widget child;

  @override
  State<Closes> createState() => _ClosesState();
}

class _ClosesState extends State<Closes> {
  late final AppRouter _router = RouterScope.of(context);

  @override
  void initState() {
    super.initState();
    _router.opened(_close, tag: widget.tag);
  }

  @override
  void dispose() {
    _router.closed(_close);
    super.dispose();
  }

  void _close() => widget.onClose();

  @override
  Widget build(BuildContext context) => widget.child;
}
