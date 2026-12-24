import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/allowed.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/select.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';
import 'channel_words.dart';

/// What the pages of a channel do whatever page is open: `useChannelPages` of `channel-page.ts`. They open on what the
/// channel is, say what was lost when the owner leaves, and give way once the service did what was asked. What came of
/// a channel is said once, wherever the owner is by then.
class ChannelWatch extends StatefulWidget {
  const ChannelWatch({required this.child, super.key});
  final Widget child;

  @override
  State<ChannelWatch> createState() => _ChannelWatchState();
}

/// The page of the channel [of]. Null: of a new one.
typedef _Page = ({ChannelId? of});

_Page? _pageOf(AppRoute route) => switch (route) {
  FixedRoute.newChannel => (of: null),
  EditChannelRoute(:final channelId) => (of: channelId),
  _ => null,
};

class _ChannelWatchState extends State<ChannelWatch> {
  late final Shown _shown = ClientScope.of(context);
  late final AppRouter _router = RouterScope.of(context);
  late final Toaster _toaster = Toaster.of(context);

  /// The page whose draft the client holds.
  _Page? _open;

  /// The channel that the page is of, as it was last seen.
  ({ChannelId channelId, String name})? _seen;

  bool _looking = false;
  bool _again = false;

  ClientState get _state => _shown.state;
  FoldClient get _client => _shown.client;

  @override
  void initState() {
    super.initState();
    _pages();
    _router.addListener(_look);
    _shown.addListener(_look);
    // What is said has to wait for the frame that is being built.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _look();
    });
  }

  @override
  void dispose() {
    _router.removeListener(_look);
    _shown.removeListener(_look);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;

  /// Each thing it does may be heard here again.
  void _look() {
    _again = true;
    if (_looking) return;
    _looking = true;
    try {
      while (_again) {
        _again = false;
        _pages();
        _acts();
        _removedElsewhere();
      }
    } finally {
      _looking = false;
    }
  }

  void _pages() {
    final page = _pageOf(allowed(_state, _router.value));
    if (page == _open) return;
    final was = _open;
    _open = page;
    if (was != null && _client.leaveChannel(was.of)) _toaster.say(t.channelPage.lost);
    if (page != null) _client.openChannel(page.of);
  }

  bool _isThere(ChannelId id) => channelById(_state, id) != null;

  void _acts() {
    for (final MapEntry(key: of, value: act) in {..._state.channelActs}.entries) {
      // The address is of its page. With a service that has no such page any more, another is on screen.
      final here = _pageOf(_router.value) == (of: of);
      switch (act.status) {
        case Sending():
          continue;
        case Failed(:final reason):
          if (here && _open == (of: of)) continue; // the page says it
          // It was removed: told below.
          if (here && of != null && !_isThere(of) && canMakeChannels(_state)) continue;
          _client.endChannelAct(of);
          _toaster.say(_failedAway(act, reason));
          if (here) _router.upToParent();
        case Accepted():
          _done(of, act, here: here);
      }
    }
  }

  void _done(ChannelId? of, ChannelAct act, {required bool here}) {
    final channelId = act.channelId ?? of!;
    switch (act.command) {
      case MakeChannel():
        // One that is not here waits for the state that is on its way. If that has it not either, it was removed.
        if (here && !_isThere(channelId) && _state.owed.state) return;
        _client.endChannelAct(of);
        if (!here) return;
        if (_isThere(channelId)) {
          // Back goes to the list, and not to a page for one more.
          _router.go(TalkRoute(channelId), beside: true);
        } else {
          _sayRemoved(act.name);
          _goHome();
        }
      case EditChannel():
        _client.endChannelAct(of);
        _toaster.say(t.channelPage.saved);
        if (here) _router.upToParent();
      default:
        _client.endChannelAct(of);
        _sayRemoved(act.name);
        final route = _router.value;
        if (route == TalkRoute(channelId) || route == EditChannelRoute(channelId)) _goHome();
    }
  }

  /// Another device removed the channel of the page. What this one asked is told by [_acts].
  void _removedElsewhere() {
    final of = _pageOf(_router.value)?.of;
    if (of == null) {
      _seen = null;
      return;
    }
    if (editable(_state, of) case final channel?) {
      _seen = (channelId: of, name: channel.name ?? '');
      return;
    }
    final was = _seen;
    if (was == null || was.channelId != of || !canMakeChannels(_state)) return;
    final act = _state.channelActs[of];
    if (act != null && act.status is! Failed) return;
    _seen = null;
    _client.endChannelAct(of);
    _sayRemoved(was.name);
    _goHome();
  }

  void _goHome() => _router.go(FixedRoute.home, beside: true);

  void _sayRemoved(String name) => _toaster.say(t.channelPage.removed(calledChannel(name)));

  /// What the owner hears of an act that failed when its page is no longer there to say it.
  String _failedAway(ChannelAct act, Reason reason) {
    final away = t.channelPage.away;
    final (called, why) = (calledChannel(act.name), whyNotDone(act.command, reason));
    return switch (act.command) {
      MakeChannel() => away.notMade(called, why),
      EditChannel() => away.notSaved(called, why),
      _ => away.notRemoved(called, why),
    };
  }
}
