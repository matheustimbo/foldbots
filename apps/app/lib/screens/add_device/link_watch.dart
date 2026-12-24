import 'package:flutter/widgets.dart';

import '../../routes/allowed.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/select.dart';

/// Leaves the link for another device when the owner leaves its page: the effect on `leaveLink` in `App.tsx`. One that
/// they asked for and that the service makes after they left would let a device in with nobody looking: the client ends
/// it. It is here and not in the page because the page may not be built by then.
class LinkWatch extends StatefulWidget {
  const LinkWatch({required this.child, super.key});
  final Widget child;

  @override
  State<LinkWatch> createState() => _LinkWatchState();
}

class _LinkWatchState extends State<LinkWatch> {
  late final Shown _shown = ClientScope.of(context);
  late final AppRouter _router = RouterScope.of(context);

  /// The app is where the link stands. The link is asked for just before the app goes there, so one that is being made
  /// elsewhere is not one that was left.
  bool _here = false;

  @override
  void initState() {
    super.initState();
    _here = _isHere;
    _router.addListener(_look);
    _shown.addListener(_look);
    // The space may have been away meanwhile, and the app gone elsewhere.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_here) _shown.client.leaveLink();
    });
  }

  @override
  void dispose() {
    _router.removeListener(_look);
    _shown.removeListener(_look);
    super.dispose();
  }

  bool get _isHere => allowed(_shown.state, _router.value) == FixedRoute.addDevice;

  void _look() {
    final was = _here;
    _here = _isHere;
    if (was && !_here) _shown.client.leaveLink();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
