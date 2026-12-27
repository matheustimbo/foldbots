import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../routes/allowed.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../ui/aloud.dart';
import '../../ui/toast.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../deferred.dart';
import 'band.dart';

/// What an update does whatever page is open: the [Band] over it, what came of the owner's last press (`update-news.ts`),
/// and the page that loads itself again once the service is back on another version (`new-page.ts`). That takes nothing
/// from the owner: it waits while something of theirs was not sent, or an answer is on its way.
///
/// A part of this build that the service does not give any more ([GoneParts]) is a sign of the same, also where the
/// service does not tell which version runs.
class UpdateWatch extends StatefulWidget {
  const UpdateWatch({required this.child, super.key});
  final Widget child;

  @override
  State<UpdateWatch> createState() => _UpdateWatchState();
}

class _UpdateWatchState extends State<UpdateWatch> {
  /// How often the page looks whether the owner still has something to lose: what they write is in no state.
  static const _look = Duration(seconds: 1);

  /// It loads again only after finding nothing this often in a row. An owner who erased a text may be about to write
  /// another.
  static const _looks = 2;

  /// Longer than most: it says which version runs now.
  static const _arrived = Duration(seconds: 5);

  /// The version that ran when this tab loaded itself again for a part that was gone.
  static const _loadedFor = 'foldbots.partGone';

  late final Shown _shown = ClientScope.of(context);
  late final AppRouter _router = RouterScope.of(context);
  late final Toaster _toaster = Toaster.of(context);
  late final ThisDevice _device = ThisDevice.of(context);
  late final GoneParts _gone = GoneParts.maybeOf(context)!;
  late final Cancel _release;
  FoldClient get _client => _shown.client;

  /// It waits for the owner.
  bool _waits = false;
  Timer? _timer;
  int _found = 0;
  bool _isLoading = false;

  bool _busy = false;
  bool _again = false;

  @override
  void initState() {
    super.initState();
    final typed = Typed.of(context);
    _release = _shown.holdsUnsent(() => !typed.isEmpty);
    _shown.addListener(_sync);
    _router.addListener(_sync);
    _gone.addListener(_sync);
    // The client tells whoever listens at once, which the first build does not take.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _sync();
    });
  }

  @override
  void dispose() {
    _shown.removeListener(_sync);
    _router.removeListener(_sync);
    _gone.removeListener(_sync);
    _timer?.cancel();
    _release();
    super.dispose();
  }

  /// What it does tells the client, which tells it.
  void _sync() {
    _again = true;
    if (_busy) return;
    _busy = true;
    try {
      while (_again) {
        _again = false;
        _tellNews(_shown.state);
        _loadWhenDue(_shown.state);
      }
    } finally {
      _busy = false;
    }
  }

  bool _isHere(ClientState state) => allowed(state, _router.value) == FixedRoute.update;

  // What came of a press

  void _tellNews(ClientState state) {
    final HeldUpdate(:asked, :hasArrived, :now) = state.update;
    final isHere = _isHere(state);
    if (hasArrived && now != null && state.status == ConnectionStatus.live && !isHere) {
      final runs = versionDate(now.running.madeAt, deviceNow(), now.offer?.madeAt);
      _toaster.say(t.update.arrived(runs), stays: _arrived);
      _client.knowArrival();
    }
    if (asked == null) return;
    if (asked.status case Failed(:final reason)) {
      final refusal = reason is Rejected ? reason.rejection : null;
      final (:says, :isRead) = _newsOf(asked.command, refusal, now, isHere: isHere);
      if (says != null) _toaster.say(says);
      if (isRead) _client.forgetUpdateAsked();
    }
  }

  /// Null words: the state says it by itself. Not read: the page of updates says it, for as long as it is on screen.
  static ({String? says, bool isRead}) _newsOf(
    Command command,
    CommandRejection? refusal,
    Update? now, {
    required bool isHere,
  }) {
    final words = t.update;
    switch (command) {
      case StartUpdate(:final offerId):
        final offered = now?.offer?.offerId;
        return switch (refusal) {
          CommandRejectionKnown.offerGone => (
            says: offered == null || offered == offerId ? words.offer.gone : words.offer.newer,
            isRead: true,
          ),
          CommandRejectionKnown.updateOpen || CommandRejectionKnown.needsComputer => (says: null, isRead: true),
          _ when isHere => (says: null, isRead: false),
          CommandRejectionKnown.computerUnreachable => (says: words.offer.silent, isRead: true),
          _ => (says: words.offer.refused, isRead: true),
        };
      case LeaveUpdate(:final runId):
        final last = now?.last;
        // Sent again after the change, it names an update that is over.
        final changed =
            last?.run.runId == runId &&
            (last?.result == UpdateResultKnown.updated || last?.result == UpdateResultKnown.wentBack);
        return switch (refusal) {
          CommandRejectionKnown.updateChanging => (says: words.tooLate, isRead: true),
          // That one ended already, and the state says how.
          CommandRejectionKnown.notFound => (says: changed ? words.tooLate : null, isRead: true),
          _ => (says: words.notLeft, isRead: true),
        };
      case _:
        return (says: null, isRead: !isHere || refusal == CommandRejectionKnown.updateOpen);
    }
  }

  // The page of the new version

  /// Whether the page has to be loaded again for a part. The service gives the page: without a connection there would be
  /// none.
  bool _lacksPart(ClientState state) =>
      !_gone.isEmpty && !_gone.stays && state.status == ConnectionStatus.live && !isChanging(state);

  LoadAgain _mayLoad() {
    if (hasNewPage(_client.state)) return _client.mayLoadAgain();
    if (_client.losesOnClosing) return LoadAgain.losesUnsent;
    return _client.state.pending.isEmpty ? LoadAgain.ready : LoadAgain.awaitsAnswer;
  }

  void _loadWhenDue(ClientState state) {
    if (_device.reload == null || _isLoading) return;
    final isNew = hasNewPage(state);
    if (!isNew && !_lacksPart(state)) {
      _timer?.cancel();
      _timer = null;
      return _wait(false);
    }
    if (_timer != null) return;
    if (!isNew && _wasLoadedFor(state)) {
      _gone.stays = true;
      return;
    }
    final may = _mayLoad();
    if (isNew && may == LoadAgain.ready) return _load();
    _found = 0;
    _wait(may == LoadAgain.losesUnsent);
    _timer = Timer.periodic(_look, (_) {
      final may = _mayLoad();
      _found = may == LoadAgain.ready ? _found + 1 : 0;
      if (_found == _looks) return _load();
      _wait(may == LoadAgain.losesUnsent);
    });
  }

  void _wait(bool waits) {
    if (!mounted || !waits && !_waits) return;
    // Built again also while it goes on: what they copied may not be all they wrote by now.
    setState(() => _waits = waits);
  }

  static String _versionOf(ClientState state) =>
      state.update.now?.running.versionId.value ?? '${state.serviceVersion ?? ''}';

  /// This version was asked for its page already, and that did not help. One that did not help is not asked for again
  /// and again by itself.
  bool _wasLoadedFor(ClientState state) {
    final version = _device.takeNote(_loadedFor);
    if (version != null) _device.note(_loadedFor, version);
    return version == _versionOf(state);
  }

  void _load() {
    final state = _client.state;
    if (!hasNewPage(state)) {
      _device.note(_loadedFor, _versionOf(state));
      // A browser that keeps no note would load the page for ever.
      if (!_wasLoadedFor(state)) {
        _timer?.cancel();
        _timer = null;
        _gone.stays = true;
        return;
      }
    }
    _isLoading = true;
    _timer?.cancel();
    ThisDevice.loadPage(_device, isNew: hasNewPage(state));
  }

  /// The owner said so: what is here goes, and without a connection it would go for nothing.
  void _reload() {
    final state = _client.state;
    if (state.status == ConnectionStatus.live) ThisDevice.loadPage(_device, isNew: hasNewPage(state));
  }

  BandKind? _kindOf(ClientState state) {
    if (_waits) return hasNewPage(state) ? BandKind.back : BandKind.lacks;
    if (!isChanging(state) || state.status == ConnectionStatus.outdated || _isHere(state)) return null;
    return state.update.isLate ? BandKind.late : BandKind.changing;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _router,
    child: widget.child,
    builder: (context, child) => Select(
      _kindOf,
      child: child,
      builder: (context, kind, child) => Stack(
        fit: StackFit.expand,
        children: [
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (kind != null) Band(kind, onReload: _reload),
              Expanded(
                key: const ValueKey('under the band'),
                // The top of the app is then no longer the top of the screen.
                child: MediaQuery.removePadding(context: context, removeTop: kind != null, child: child!),
              ),
            ],
          ),
          Positioned(left: 0, top: 0, child: Aloud(kind?.says)),
        ],
      ),
    ),
  );
}
