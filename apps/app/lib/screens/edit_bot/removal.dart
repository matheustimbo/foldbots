import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../new_bot/controls.dart';
import '../new_bot/making_words.dart';

typedef _Shows = ({String name, bool working, List<String> channels, ActStatus? status});

/// What goes with the bot and what stays, before the button that asks.
class Removal extends StatefulWidget {
  const Removal(this.botId, {required this.onAsk, super.key});
  final BotId botId;

  /// Another question of the page gives way to this one.
  final VoidCallback onAsk;

  @override
  State<Removal> createState() => _RemovalState();
}

class _RemovalState extends State<Removal> {
  late final _client = ClientScope.of(context).client;
  final _asking = Asking.standing();
  final _acts = GlobalKey();

  /// What stands with the button now, and was not there before.
  ActStatus? _with;

  @override
  void initState() {
    super.initState();
    _asking.addListener(_changed);
  }

  void _changed() => setState(() {});

  @override
  void dispose() {
    _asking.dispose();
    super.dispose();
  }

  _Shows? _shows(ClientState state) {
    final bot = botById(state, widget.botId);
    if (bot == null) return null;
    return (
      name: bot.name,
      working: isAtWork(bot),
      channels: [
        for (final channel in state.channels)
          if (channel.botIds.contains(bot.botId) && directBot(state, channel) == null)
            isolate(channelName(state, channel)),
      ],
      status: state.botRemovals[bot.botId],
    );
  }

  static bool _same(_Shows? a, _Shows? b) {
    if (a == null || b == null) return a == b;
    return (a.name, a.working, a.status) == (b.name, b.working, b.status) && listEquals(a.channels, b.channels);
  }

  @override
  Widget build(BuildContext context) => Select(
    _shows,
    same: _same,
    builder: (context, shows, _) => shows == null ? const SizedBox.shrink() : _inside(context, shows),
  );

  /// Why it was not removed comes with the button: all of them in view.
  void _follow(ActStatus? now) {
    if (now == _with) return;
    _with = now;
    if (now != null) _bringUp();
  }

  void _bringUp() => WidgetsBinding.instance.addPostFrameCallback((_) {
    final acts = mounted ? _acts.currentContext?.findRenderObject() : null;
    acts?.showOnScreen();
    // STAND-IN: a question is withdrawn when its button moves after this frame, also when it is this that moves it. So
    // it is where it will be before the question looks.
    acts?.owner?.flushLayout();
  });

  Widget _inside(BuildContext context, _Shows shows) {
    final (:name, :working, :channels, :status) = shows;
    final words = t.editBot.remove;
    final busy = status != null && status is! Failed;
    _asking.about([widget.botId.value, name, ...channels, working, busy].join('\n'));
    final asks = _asking.isAsking;
    _follow(status is Failed || status is Unsure ? status : null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _WhatGoes([
          (
            words.goes,
            [
              words.theBot,
              if (channels.isNotEmpty) words.leavesChannels(t.newBot.list(channels), channels.length),
              if (working) words.endsWork,
            ].join(' '),
          ),
          (words.stays, words.theFolder),
          (words.stays, words.theTalk),
        ]),
        if (status case Failed(:final reason))
          Padding(padding: const EdgeInsets.only(top: 13), child: Trouble(t.devices.nothingRemoved(notDone(reason)))),
        if (status is Unsure)
          Semantics(
            container: true,
            liveRegion: true,
            child: Padding(padding: const EdgeInsets.only(top: 7), child: Hint(words.notKnownYet)),
          ),
        FoldActions(
          key: _acts,
          children: [
            if (busy)
              Press(
                onPress: () {},
                dim: true,
                color: context.fold.color.removeButton,
                radius: foldRadius,
                child: FoldAskFace(t.devices.removing, asks: false, busy: true),
              )
            else
              AskPress(
                asking: _asking,
                onAsk: () {
                  widget.onAsk();
                  _client.heardRemoval(widget.botId);
                  _bringUp(); // "Cancelar" comes with the question
                },
                onConfirm: () => _client.removeBot(widget.botId),
                color: asks ? null : context.fold.color.removeButton,
                radius: foldRadius,
                child: FoldAskFace(asks ? t.devices.confirm : words.ask(isolate(name)), asks: asks),
              ),
            if (asks) FoldButton(t.devices.cancel, quiet: true, onPress: _asking.cancel),
          ],
        ),
        Aloud(
          asks
              ? t.devices.again
              : _asking.wasWithdrawn
              ? t.confirm.withdrawn
              : null,
        ),
      ],
    );
  }
}

/// Each with what it is about. The first one is what is lost.
class _WhatGoes extends StatelessWidget {
  const _WhatGoes(this.all);
  final List<(String, String)> all;

  @override
  Widget build(BuildContext context) => Table(
    columnWidths: const {0: IntrinsicColumnWidth(), 1: FlexColumnWidth()},
    children: [
      for (final (i, (what, says)) in all.indexed)
        TableRow(
          children: [
            Padding(
              padding: EdgeInsets.only(top: i == 0 ? 0 : 7, right: 14),
              child: Text(
                what,
                style: TextStyles.hintStrong.copyWith(color: i == 0 ? context.fold.color.stoppedTalk : null),
              ),
            ),
            Padding(
              padding: EdgeInsets.only(top: i == 0 ? 0 : 7),
              child: Text(says, style: TextStyles.hint),
            ),
          ],
        ),
    ],
  );
}
