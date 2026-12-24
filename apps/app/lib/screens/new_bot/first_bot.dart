import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/press.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';
import '../bot_folder/folder_trail.dart';
import 'making_words.dart';

/// Before there is a bot, and when there is one with nothing said to it yet: `FirstBot.tsx`. The list and the
/// conversation mount them, so nothing here asks for the pages that load late.

typedef _Shows = ({BotDraft? draft, bool isSending, bool hadNone});

/// The home of an owner who may make a bot, and has none here.
class NoBotYet extends StatelessWidget {
  const NoBotYet({this.beside = false, super.key});

  /// On the empty side of a window with two columns, and not in the list.
  final bool beside;

  static _Shows _shows(ClientState state) =>
      (draft: state.draft, isSending: state.making?.status is Sending, hadNone: state.hadBots == false);

  @override
  Widget build(BuildContext context) {
    final card = Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      child: Select(_shows, builder: (context, shows, _) => _card(context, shows)),
    );
    if (!beside) return card;
    return ConstrainedBox(constraints: const BoxConstraints(maxWidth: 522), child: card);
  }

  Widget _card(BuildContext context, _Shows shows) {
    final (:draft, :isSending, :hadNone) = shows;
    final words = t.newBot.first;
    if (isSending) {
      final words = t.newBot.onItsWay;
      return _BotCard(
        head: words.head,
        says: words.says(draft == null ? null : spokenOf(draft)),
        waits: (draft?.look ?? firstLook, 72),
        what: words.what,
        go: words.follow,
      );
    }
    if (!hadNone) {
      final words = t.newBot.emptySpace;
      return _BotCard(head: words.head, says: words.says, what: words.what, go: words.start);
    }
    if (draft == null || !draft.touched) {
      return _BotCard(head: words.head, says: words.says, waits: (firstLook, 96), what: words.what, go: words.start);
    }
    final missing = [
      if (draft.at != MakeStep.rest && !draft.answered.contains(draft.at)) draft.at,
      ...stepsLeft(draft),
    ];
    return _BotCard(
      head: words.head,
      says: words.waits(spokenOf(draft)),
      waits: (draft.look, 72),
      what: missing.isEmpty
          ? words.onlyToCheck
          : words.missing(t.newBot.list([for (final step in missing) thingOf(step)]), missing.length),
      go: words.goOn,
      again: words.again,
    );
  }
}

class _BotCard extends StatelessWidget {
  const _BotCard({
    required this.head,
    required this.says,
    required this.what,
    required this.go,
    this.waits,
    this.again,
  });
  final String head;
  final String says;
  final String what;

  /// What opens the page that makes one.
  final String go;

  /// The face of the bot to come, and its size.
  final (Look, double)? waits;

  /// What forgets all that was filled in.
  final String? again;

  @override
  Widget build(BuildContext context) => PaperCard(
    icon: Pic.bot,
    head: head,
    says: says,
    children: [
      if (waits case (final look, final size)?)
        Padding(
          padding: const EdgeInsets.only(top: 14, bottom: 2),
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            heightFactor: 1,
            child: _Face(look, FoldieState.idle, size),
          ),
        ),
      Padding(
        padding: EdgeInsets.only(top: waits == null ? 6 : 8),
        child: Text(what, style: TextStyles.body),
      ),
      Padding(
        padding: const EdgeInsets.only(top: 16),
        child: MainButton(
          go,
          onPress: () => RouterScope.of(context).go(FixedRoute.newBot, beside: context.shellWidth.beside),
        ),
      ),
      if (again case final again?)
        Padding(
          padding: const EdgeInsets.only(top: 6),
          child: QuietButton(
            again,
            onPress: () {
              if (ClientScope.of(context).client.dropDraft()) Toaster.of(context).say(t.newBot.dropped);
            },
          ),
        ),
    ],
  );
}

class _Face extends StatelessWidget {
  const _Face(this.look, this.state, this.size);
  final Look look;
  final FoldieState state;
  final double size;

  @override
  Widget build(BuildContext context) =>
      Foldie(look: lookOf(look), state: state, name: '', size: size, decorative: true, gestures: FoldieGestures.tap);
}

/// The first things to ask a bot, after what it does and where it works.
List<String> _requestsFor(Bot bot, FolderPath? folder) {
  final words = t.newBot.arrived;
  final own = ideaOf(bot.job ?? '')?.requests ?? words.requests;
  return folder == null || namesIn(folder).first == botsFolder.value ? own : [words.whatIsThere, ...own.take(2)];
}

/// A conversation with nothing in it.
class Arrived extends StatelessWidget {
  const Arrived({
    required this.bot,
    required this.first,
    required this.folder,
    required this.text,
    required this.onTake,
    super.key,
  });
  final Bot bot;

  /// It is the only one that the owner ever had.
  final bool first;

  /// Where it works, when it was made since the app started: `BotPages.arrived`.
  final FolderPath? folder;

  /// What is in the field.
  final String text;

  /// The request goes to the field, and is not sent.
  final ValueChanged<String> onTake;

  @override
  Widget build(BuildContext context) {
    final words = t.newBot.arrived;
    final folder = this.folder;
    final talk = context.talk;
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 440),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 20),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              _Face(bot.look, FoldieState.done, first ? 96 : 76),
              Padding(
                padding: const EdgeInsets.only(top: 10),
                child: Text(
                  first ? words.says(isolate(bot.name)) : isolate(bot.job ?? bot.name),
                  style: TextStyles.title,
                  textAlign: TextAlign.center,
                ),
              ),
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 330),
                  child: Text.rich(
                    TextSpan(
                      children: [
                        if (first)
                          TextSpan(text: words.hint)
                        else ...[
                          if (folder != null) ...[
                            TextSpan(text: '${words.worksIn(isolate(bot.name))} '),
                            trailOf(context, folder),
                            const TextSpan(text: '. '),
                          ],
                          TextSpan(text: words.askFirst),
                        ],
                      ],
                    ),
                    style: TextStyles.body.copyWith(color: talk.support),
                    textAlign: TextAlign.center,
                  ),
                ),
              ),
              if (first)
                Padding(
                  padding: const EdgeInsets.only(top: 18),
                  child: Semantics(
                    container: true,
                    explicitChildNodes: true,
                    label: words.ideas,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      spacing: 8,
                      children: [
                        for (final request in _requestsFor(bot, folder))
                          _Request(request, taken: text == request, onPress: () => onTake(request)),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Request extends StatelessWidget {
  const _Request(this.says, {required this.taken, required this.onPress});
  final String says;
  final bool taken;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return Press(
      onPress: onPress,
      selected: taken,
      color: taken ? talk.own : context.fold.color.plate,
      radius: const BorderRadius.all(Radius.circular(12)),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 48),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
          child: Center(
            heightFactor: 1,
            child: Text(
              says,
              style: TextStyles.strong.copyWith(color: taken ? talk.ownText : context.fold.color.text),
              textAlign: TextAlign.center,
            ),
          ),
        ),
      ),
    );
  }
}
