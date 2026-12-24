import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/select.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';

/// What the pages that make and edit a bot do beyond themselves: where their addresses lead, what is kept or lost as
/// the owner leaves, and what is said of a bot once the service answers, wherever the owner is by then.
///
/// There is one for each app, from the first page that asks for it on. STAND-IN for a place in the shell: until it is
/// asked for there, `BotPages.of(context)` in its `initState`, the app says nothing of a bot that was asked for before
/// it was started again.
final class BotPages {
  BotPages._(this._router, this._shown, this._toaster) : _here = _router.value, _last = _router.last {
    _router.addListener(_sync);
    _shown.addListener(_sync);
    // The first page that asks is being built.
    WidgetsBinding.instance.addPostFrameCallback((_) => _sync());
  }

  static final _all = Expando<BotPages>();
  static BotPages of(BuildContext context) {
    final router = RouterScope.of(context);
    return _all[router] ??= BotPages._(router, ClientScope.of(context), Toaster.of(context));
  }

  final AppRouter _router;
  final Shown _shown;
  final Toaster _toaster;
  FoldClient get _client => _shown.client;

  /// Where each bot made since the app started works, for the first look at its conversation.
  final arrived = <BotId, FolderPath>{};

  AppRoute _here;
  AppRoute? _last;

  /// Where the owner came from to the page on screen: a page gives the focus back by it.
  AppRoute? get last => _last;

  bool _isMaking = false;

  bool _busy = false;
  bool _again = false;

  /// What it does tells the client and the router, which tell it.
  void _sync() {
    _again = true;
    if (_busy) return;
    _busy = true;
    try {
      while (_again) {
        _again = false;
        _look();
      }
    } finally {
      _busy = false;
    }
  }

  void _look() {
    final state = _shown.state;
    if (state.space == null) {
      _isMaking = false;
      return arrived.clear();
    }
    final asked = _router.value;
    final to = _allowed(state, asked);
    if (to != asked) return _router.go(to, beside: true);
    if (to != _here) {
      _last = _here;
      _here = to;
    }
    _making(state, on: to.isMaking);
  }

  /// Where the owner can be with what this service has: an address may ask for what an older one does not.
  static AppRoute _allowed(ClientState state, AppRoute asked) {
    if (!asked.isMaking) return asked;
    if (!canMakeBots(state)) return FixedRoute.home;
    // A bot that is being made stays as it was asked for.
    if (state.making?.status is Sending) return FixedRoute.newBot;
    if (asked == FixedRoute.botFolder && !offers(state, AbilityKnown.existingFolders)) return FixedRoute.newBot;
    return asked;
  }

  /// The page opens on what was filled in, keeps it when the owner leaves, and goes to the bot once it is there.
  void _making(ClientState state, {required bool on}) {
    final making = state.making;
    if (on != _isMaking) {
      _isMaking = on;
      if (on) {
        if (state.draft?.touched == true && making == null) _toaster.say(t.newBot.resumed);
      } else if (_client.leaveDraft() && making?.status is! Sending) {
        _toaster.say(t.newBot.kept);
      }
    }
    final made = making?.status is Accepted ? making?.made : null;
    if (made == null) {
      if (on && state.draft == null) _client.openDraft();
      return;
    }
    if (on && !state.channels.any((channel) => channel.channelId == made.channelId)) return;
    if (made.folder case final folder?) arrived[made.botId] = folder;
    if (on) {
      if (making!.command.folder is UseFolder && (state.devices?.length ?? 0) > 1) {
        _toaster.say(t.newBot.othersAreTold);
      }
      // Back goes to the list, and not to a page for one more.
      _router.go(TalkRoute(made.channelId), beside: true);
    }
    _client.leaveMade();
  }
}
