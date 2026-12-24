import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/router.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../words/words.dart';
import '../edit_bot/bot_pages.dart';
import 'controls.dart';
import 'guided_bot.dart';
import 'quick_bot.dart';

/// Makes a bot: led by the hand for the first one of all, and all in sight from the second on.
class NewBotScreen extends StatefulWidget {
  const NewBotScreen({super.key});

  @override
  State<NewBotScreen> createState() => _NewBotScreenState();
}

class _NewBotScreenState extends State<NewBotScreen> {
  late final BotPages _pages;

  @override
  void initState() {
    super.initState();
    _pages = BotPages.of(context);
  }

  @override
  Widget build(BuildContext context) => KeyedSubtree(
    key: const ValueKey('making a bot'),
    child: Select(
      (state) => (
        full: state.making?.status is Sending ? null : fullOf(state),
        page: state.draft?.page,
        removes: offers(state, AbilityKnown.removeBots),
      ),
      builder: (context, now, _) {
        final (:full, :page, :removes) = now;
        final back = RouterScope.of(context).up;
        if (full != null) return _Full(full, removes: removes, onBack: back);
        return switch (page) {
          MakePage.guided => GuidedBot(pages: _pages, onBack: back),
          MakePage.quick => QuickBot(pages: _pages, onBack: back),
          // It opens in a moment, or the bot was made and the app goes to it.
          null => PageFrame(title: t.newBot.title, back: t.newBot.back, onBack: back, child: const SizedBox.shrink()),
        };
      },
    ),
  );
}

class _Full extends StatelessWidget {
  const _Full(this.full, {required this.removes, required this.onBack});
  final FullOf full;
  final bool removes;
  final VoidCallback onBack;

  @override
  Widget build(BuildContext context) {
    final words = t.newBot.limit;
    final (:says, :what, :remove, :go) = switch (full) {
      FullOf.bots => (says: words.bots.says, what: words.bots.what, remove: words.bots.remove, go: words.bots.go),
      FullOf.conversations => (
        says: words.conversations.says,
        what: words.conversations.what,
        remove: words.conversations.remove,
        go: words.conversations.go,
      ),
    };
    return PageFrame(
      title: t.newBot.title,
      back: t.newBot.back,
      onBack: onBack,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
        child: PaperCard(
          icon: Pic.stop,
          head: words.head,
          says: says,
          children: [
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Text(removes ? '$what $remove' : what, style: TextStyles.body),
            ),
            Padding(
              padding: const EdgeInsets.only(top: 16),
              child: MainButton(go, onPress: onBack),
            ),
          ],
        ),
      ),
    );
  }
}
