import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../routes/allowed.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/select.dart';
import '../../ui/toast.dart';
import '../../words/channel_editor_pt_br.dart';
import '../../words/words.dart';
import '../new_bot/making_words.dart';
import 'bot_pages.dart';
import 'leaving.dart';

/// What the pages that make and edit a bot do whatever page is open: `useMakingPage` and `useEditingPage`. What the
/// owner filled in is kept or lost as they leave, and what came of what they asked is said wherever they are by then.
class BotWatch extends StatefulWidget {
  const BotWatch({required this.child, super.key});
  final Widget child;

  @override
  State<BotWatch> createState() => _BotWatchState();
}

class _BotWatchState extends State<BotWatch> {
  late final AppRouter _router = RouterScope.of(context);
  late final Shown _shown = ClientScope.of(context);
  late final Toaster _toaster = Toaster.of(context);
  late final BotPages _pages = BotPages.of(context);
  late final ThisDevice _device = ThisDevice.of(context);
  FoldClient get _client => _shown.client;

  late AppRoute _here = allowed(_shown.state, _router.value);
  bool _isMaking = false;

  /// The bot whose page is on screen.
  BotId? _edits;

  /// The bot that the address is of, as it was last seen, and whether the owner had changes to it.
  ({BotId botId, String name, bool isChanged})? _seen;

  /// The browser asks before it leaves the page: the changes to a bot live in it.
  bool _holds = false;

  bool _busy = false;
  bool _again = false;

  @override
  void initState() {
    super.initState();
    _router.addListener(_sync);
    _shown.addListener(_sync);
    // The client tells whoever listens at once, which the first build does not take.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _sync();
    });
  }

  @override
  void dispose() {
    _router.removeListener(_sync);
    _shown.removeListener(_sync);
    _hold(false);
    super.dispose();
  }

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
    _hold(state.space != null && hasBotEdit(state));
    // The device is shut out, and this goes in a moment.
    if (state.space == null) return;
    final asked = _router.value;
    final to = allowed(state, asked);
    if (to != _here) {
      _pages.last = _here;
      _here = to;
    }
    _making(state, on: to.isMaking);
    _editing(state, to is EditBotRoute ? to.botId : null);
    _saved(state);
    _paused(state);
    _removed(state);
    _gone(state, asked, to);
  }

  void _hold(bool holds) {
    if (holds != _holds) _device.holdLeaving(_holds = holds);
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
    if (made.folder case final folder?) _pages.arrived[made.botId] = folder;
    if (on) {
      if (making!.command.folder is UseFolder && (state.devices?.length ?? 0) > 1) {
        _toaster.say(t.newBot.othersAreTold);
      }
      // Back goes to the list, and not to a page for one more.
      _router.go(TalkRoute(made.channelId), beside: true);
    }
    _client.leaveMade();
  }

  void _editing(ClientState state, BotId? botId) {
    if (botId != _edits) {
      final left = _edits;
      _edits = botId;
      if (left != null && _client.leaveEdit()) _toaster.say(t.editBot.notSaved);
    }
    if (botId != null && state.edit?.botId != botId && state.savings[botId]?.status is! Accepted) {
      _client.openEdit(botId);
    }
  }

  bool _isAt(BotId botId) => switch (_router.value) {
    EditBotRoute(botId: final now) => now == botId,
    _ => false,
  };

  static String _nameOf(ClientState state, BotId botId) => named(botById(state, botId)?.name ?? t.bot.unnamed);

  void _saved(ClientState state) {
    final words = t.editBot;
    for (final MapEntry(key: botId, value: saving) in state.savings.entries) {
      final isHere = _isAt(botId);
      final name = _nameOf(state, botId);
      final leaving = isHere && (_pages.leaving.value?.isSaving ?? false) ? _pages.leaving.value : null;
      if (leaving != null && _goes(leaving, state, botId, saving)) continue;
      switch (saving.status) {
        case Accepted():
          // What was set aside while the bot works is still on the page.
          final isLeft = _client.state.edit?.botId == botId;
          _toaster.say(
            isLeft
                ? words.savedRest
                : saving.command.folder == null
                ? words.saved
                : words.startsOver(name),
          );
          _client.heardSaving(botId);
          if (isHere && !isLeft) _router.up();
        case Failed(:final reason) when !isHere:
          _toaster.say(
            reason == Unheard.neverKnown ? words.away.neverKnown(name) : words.away.notSaved(name, notDone(reason)),
          );
          _client.heardSaving(botId);
        case _:
      }
    }
  }

  /// The owner leaves the page once it is saved. What waits for the work of the bot is not kept. What was not saved is on
  /// the page, which says why.
  bool _goes(Leaving leaving, ClientState state, BotId botId, Saving saving) {
    if (saving.status is Sending) return false;
    _pages.leaving.value = null;
    if (saving.status is! Accepted) {
      _router.go(leaving.here.at(EditPart.all), beside: true);
      return false;
    }
    final edit = _client.state.edit;
    final left = edit?.botId == botId ? changesOf(state, edit!) : const BotChanges();
    _toaster.say(
      !left.isEmpty
          ? channelEditorWords.leaving.savedBut(namesOfParts(left))
          : saving.command.folder == null
          ? t.editBot.saved
          : t.editBot.startsOver(_nameOf(state, botId)),
    );
    _client.heardSaving(botId);
    if (!left.isEmpty) _client.dropEdit();
    leaving.go();
    return true;
  }

  void _paused(ClientState state) {
    final words = t.editBot;
    for (final MapEntry(key: botId, value: asked) in state.pauses.entries) {
      final name = _nameOf(state, botId);
      switch (asked.status) {
        case Failed(:final reason):
          _toaster.say(words.nothingChanged(notDone(reason)));
        case Accepted():
          // That page has a row for it.
          if (_router.value != FixedRoute.notMine) {
            _toaster.say(asked.paused ? words.paused(name) : words.resumed(name));
          }
        case _:
          continue;
      }
      _client.heardPause(botId);
    }
  }

  void _removed(ClientState state) {
    final words = t.editBot;
    for (final MapEntry(key: botId, value: status) in state.botRemovals.entries) {
      final isHere = _isAt(botId);
      if (botById(state, botId) == null) {
        final was = state.removedBots?.where((bot) => bot.botId == botId).firstOrNull;
        _toaster.say(words.remove.done(named(was?.name ?? t.bot.unnamed)));
        _client.heardRemoval(botId);
        if (isHere) _router.go(FixedRoute.home, beside: true);
      } else if (status case Failed(:final reason) when !isHere) {
        _toaster.say(words.away.notRemoved(_nameOf(state, botId), notDone(reason)));
        _client.heardRemoval(botId);
      }
    }
  }

  /// The bot of the page is not there any more, or was never the owner's to edit.
  void _gone(ClientState state, AppRoute asked, AppRoute to) {
    final was = _seen;
    final bot = asked is EditBotRoute ? botById(state, asked.botId) : null;
    _seen = bot == null ? null : (botId: bot.botId, name: bot.name, isChanged: hasBotEdit(state));
    if (asked is! EditBotRoute || to is EditBotRoute) return;
    // Another device removed it. What this one asked is told above.
    if (was != null && bot == null && was.botId == asked.botId && !state.botRemovals.containsKey(was.botId)) {
      final name = named(was.name);
      _toaster.say(was.isChanged ? t.editBot.away.left(name) : t.editBot.remove.done(name));
    }
    // The address says where the page is, or going back would lead to it again.
    if (_isAt(asked.botId)) _router.go(AppRoute.talkOf(asked.back), beside: true);
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
