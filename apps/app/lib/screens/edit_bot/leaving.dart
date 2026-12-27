import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/allowed.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../table.dart';
import 'bot_pages.dart';

/// Nobody goes from the page that edits a bot, or from an [UnsavedPage], by any way, with changes that were not asked
/// about. The question is over everything, and what is behind it is out of reach.
class AsksBeforeLeaving extends StatefulWidget {
  const AsksBeforeLeaving({required this.child, super.key});
  final Widget child;

  @override
  State<AsksBeforeLeaving> createState() => _AsksBeforeLeavingState();
}

class _AsksBeforeLeavingState extends State<AsksBeforeLeaving> {
  late final AppRouter _router = RouterScope.of(context);
  late final Shown _shown = ClientScope.of(context);
  late final ValueNotifier<Leaving?> _leaving = BotPages.of(context).leaving;

  late final _unsaved = UnsavedPage.of(context);

  /// Where the owner goes from an [UnsavedPage], while they are asked.
  VoidCallback? _goes;

  /// What had the focus when it was asked.
  FocusNode? _held;
  bool _isAsking = false;

  @override
  void initState() {
    super.initState();
    _router
      ..guard = _holds
      ..addListener(_look);
    _shown.addListener(_look);
    _leaving.addListener(_changed);
  }

  @override
  void dispose() {
    _router
      ..guard = null
      ..removeListener(_look);
    _shown.removeListener(_look);
    _leaving.removeListener(_changed);
    super.dispose();
  }

  /// The page of the bot, when it has changes that are not on their way to the service.
  EditBotRoute? get _here {
    final state = _shown.state;
    if (state.space == null) return null;
    final here = allowed(state, _router.value);
    return here is EditBotRoute && hasBotEdit(state) && !isInAir(state.savings[here.botId]?.status) ? here : null;
  }

  bool _holds(AppRoute? to, VoidCallback go) {
    if (_unsaved.page?.loses(to) ?? false) {
      _goes = go;
      _changed();
      return true;
    }
    final here = _here;
    if (here == null || (to is EditBotRoute && to.botId == here.botId)) return false;
    _leaving.value = Leaving(here, go);
    return true;
  }

  /// There is nothing to ask about any more.
  void _look() {
    if (_goes != null && _unsaved.page == null) _stay();
    final leaving = _leaving.value;
    if (leaving == null || leaving.isSaving && allowed(_shown.state, _router.value) is EditBotRoute) return;
    if (_here == null) _leaving.value = null;
  }

  void _changed() {
    final asks = _leaving.value != null || _goes != null;
    if (asks != _isAsking) {
      if (asks) {
        _held = FocusManager.instance.primaryFocus;
      } else {
        final held = _held;
        _held = null;
        // It cannot take the focus while it is out of reach.
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (held?.context?.mounted ?? false) held!.requestFocus();
        });
      }
    }
    setState(() => _isAsking = asks);
  }

  void _stay() {
    _leaving.value = null;
    if (_goes == null) return;
    _goes = null;
    _changed();
  }

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      ExcludeFocus(excluding: _isAsking, child: widget.child),
      if (_goes case final go?)
        ?_unsaved.page?.asks(() {
          _stay();
          go();
        }, _stay)
      else if (_isAsking)
        leavingSheet(onStay: _stay),
    ],
  );
}
