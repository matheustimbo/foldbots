import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../words/words.dart';
import 'channel_form.dart';

/// Makes a channel, or changes one: `ChannelPage.tsx`.
class ChannelScreen extends StatelessWidget {
  const ChannelScreen({this.channelId, super.key});

  /// The channel it changes. Null: a new one.
  final ChannelId? channelId;

  _Stage _stage(ClientState state) {
    final id = channelId;
    final act = state.channelActs[id];
    // One that is being made, or was a moment ago, has its place.
    if (id == null && (act == null || act.status is Failed)) {
      if (isFull(state)) return _Plain.full;
      // With enough bots in all, none is looked for.
      final here = botsFor(state, null);
      if (here.length < channelBotsMin) {
        return _Few(here.length, here.firstOrNull?.name, makesBots: canMakeBots(state));
      }
    }
    final draft = state.channelDraft;
    return draft != null && draft.of?.channelId == id ? _Plain.form : _Plain.nothing;
  }

  @override
  Widget build(BuildContext context) => Select(
    _stage,
    builder: (context, stage, _) {
      final ChannelPageWords(:title, :limit, :few) = t.channelPage;
      final router = RouterScope.of(context);
      Widget page(Widget child) => PageFrame(title: title, back: t.newBot.back, onBack: router.up, child: child);
      return switch (stage) {
        _Plain.form => ChannelForm(channelId),
        _Plain.nothing => page(const SizedBox.shrink()),
        _Plain.full => page(
          _OneCard(icon: Pic.stop, head: limit.head, says: limit.says, what: limit.what, go: limit.go, onGo: router.up),
        ),
        _Few(:final bots, :final only, :final makesBots) => page(
          _OneCard(
            icon: Pic.talk,
            head: few.head,
            says: few.says,
            what: [few.what(only == null ? null : isolate(only)), if (makesBots) few.make(bots)].join(' '),
            go: makesBots ? t.newBot.title : limit.go,
            onGo: makesBots ? () => router.go(FixedRoute.newBot, beside: true) : router.up,
          ),
        ),
      };
    },
  );
}

/// What stands on the page.
sealed class _Stage {
  const _Stage();
}

enum _Plain implements _Stage {
  form,

  /// It opens in a moment.
  nothing,

  /// Bots and channels are as many as there can be.
  full,
}

/// Fewer than two bots are in the space.
final class _Few implements _Stage {
  const _Few(this.bots, this.only, {required this.makesBots});
  final int bots;
  final String? only;
  final bool makesBots;

  @override
  bool operator ==(Object other) =>
      other is _Few && other.bots == bots && other.only == only && other.makesBots == makesBots;
  @override
  int get hashCode => Object.hash(bots, only, makesBots);
}

/// In the place of the form.
class _OneCard extends StatelessWidget {
  const _OneCard({
    required this.icon,
    required this.head,
    required this.says,
    required this.what,
    required this.go,
    required this.onGo,
  });
  final Pic icon;
  final String head;
  final String says;
  final String what;
  final String go;
  final VoidCallback onGo;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(16, 14, 16, 0),
    child: PaperCard(
      icon: icon,
      head: head,
      says: says,
      children: [
        const SizedBox(height: 8),
        Text(what, style: TextStyles.body),
        const SizedBox(height: 16),
        MainButton(go, onPress: onGo),
      ],
    ),
  );
}
