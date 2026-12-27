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

  bool get _isChannelOfList => _now is EditChannelRoute && _history.cameFrom == FixedRoute.home.hash;

  /// Where [up] leads.
  AppRoute get above => _isChannelOfList ? FixedRoute.home : _now.parent;

  /// To the place above, or to the list that the page of a channel was opened from.
  void up() {
    if (_isChannelOfList) {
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
  final List<VoidCallback> _open = [];

  void opened(VoidCallback close) => _changeOpen(() => _open.add(close));
  void closed(VoidCallback close) => _changeOpen(() => _open.remove(close));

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
    _open.last();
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
  const Closes({required this.onClose, required this.child, super.key});
  final VoidCallback onClose;
  final Widget child;

  @override
  State<Closes> createState() => _ClosesState();
}

class _ClosesState extends State<Closes> {
  late final AppRouter _router = RouterScope.of(context);

  @override
  void initState() {
    super.initState();
    _router.opened(_close);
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
