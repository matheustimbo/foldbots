import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState, FoldieStill;

import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/rows.dart';
import '../../words/channel_editor_pt_br.dart';
import '../../words/sentences.dart';
import '../new_bot/making_words.dart';

/// What the page knows of a bot that may work in a folder.
@immutable
final class Worker {
  Worker(Bot bot) : name = bot.name, look = bot.look;
  final String name;
  final Look look;

  @override
  bool operator ==(Object other) => other is Worker && other.name == name && sameLook(other.look, look);
  @override
  int get hashCode => name.hashCode;
}

/// What the owner can do about a folder that serves no bot.
sealed class FolderStep {
  const FolderStep();
}

/// To a folder that is there, or to their home.
final class GoTo extends FolderStep {
  const GoTo(this.path);
  final FolderPath path;
}

final class MakeThis extends FolderStep {
  const MakeThis(this.path);
  final FolderPath path;
}

/// To name a folder inside the one that is open.
final class NameOne extends FolderStep {
  const NameOne();
}

final class TryAgain extends FolderStep {
  const TryAgain();
}

/// Why the folder that the owner asked for serves no bot. It says no cause that the service did not name.
final class FolderWhy {
  const FolderWhy(this.head, this.says, {required this.step, this.other, this.pic = Pic.folder, this.by});
  final String head;
  final String says;
  final FolderStep step;
  final FolderStep? other;
  final Pic pic;

  /// Whose folder it is about, in the place of [pic].
  final Worker? by;
}

/// Null: it serves, or that is not known yet. [moves]: the bot that leaves its folder for another.
FolderWhy? whyNoBot(Place place, Written written, Map<BotId, Worker> bots, {BotId? moves}) {
  final words = channelEditorWords.folder;
  final Place(:open, :trouble) = place;
  if (trouble == null) return _onlyInside(place, bots, moves);
  final around = GoTo(open);
  // The names of what was asked for that could not be reached.
  final beyond = switch (written) {
    WrittenPath(:final path) => namesIn(path).skip(namesIn(open).length).toList(),
    WrittenWrong() => const <String>[],
  };
  switch (trouble) {
    case FolderMissing(:final name, :final make):
      final at = beyond.lastIndexOf(name);
      final holder = at > 0 ? beyond[at - 1] : lastName(open);
      return FolderWhy(
        words.missing(named(name), holder == '' ? words.atHome : words.within(named(holder))),
        make == null ? words.missingMoved : words.missingMake,
        pic: Pic.search,
        step: make == null ? around : MakeThis(make),
        other: make == null ? null : around,
      );
    case FolderOfBot(:final botId):
      final bot = bots[botId];
      final name = bot == null ? words.aBot : isolate(bot.name);
      if (botId != null && botId == moves) {
        return FolderWhy(words.ownNow(name), words.ownNowSays, step: around, by: bot);
      }
      return FolderWhy(
        beyond.length > 1 ? words.takenAbove(name, named(beyond.first)) : words.taken(name),
        words.takenSays(bot == null ? null : name),
        step: around,
        by: bot,
      );
    case FolderClosed.notAllowed:
      return FolderWhy(
        words.notAllowed,
        switch (written) {
          WrittenPath() => words.notAllowedSays,
          WrittenWrong(hidden: true) => words.hiddenSays,
          WrittenWrong() => words.noPathSays,
        },
        pic: Pic.lock,
        step: const GoTo(homeFolder),
      );
    case FolderClosed.othersCanWrite:
      return FolderWhy(words.others, words.othersSay, pic: Pic.people, step: around);
    case FolderClosed.cannotWork:
      return FolderWhy(words.closed, words.closedSays, step: const TryAgain(), other: around);
    case FolderRefused(:final reason):
      final isFolder = reason == const Rejected(CommandRejectionKnown.folderRefused);
      return FolderWhy(words.refused, isFolder ? words.refusedSays : whyNot(reason), step: around);
  }
}

/// The folder is there, and a bot can only be in one inside it.
FolderWhy? _onlyInside(Place place, Map<BotId, Worker> bots, BotId? moves) {
  final words = channelEditorWords.folder;
  final Place(:open, :state, :list) = place;
  if (state is! PlaceKnown) return null;
  final name = named(lastName(open));
  if (namesIn(open).length == 1) {
    return FolderWhy(words.inside(name), words.topSays(name), step: const NameOne());
  }
  switch (state.state) {
    case FolderStateKnown.openOnly:
      return FolderWhy(words.inside(name), words.insideSays, step: const NameOne());
    case FolderStateKnown.holdsBot:
      final holding = [
        for (final each in list?.folders ?? const <FolderEntry>[])
          if (each.state == FolderStateKnown.takenByBot || each.state == FolderStateKnown.holdsBot) each,
      ];
      final known = [
        for (final each in holding)
          if (each.state == FolderStateKnown.takenByBot)
            if (bots[each.botId] case final bot?) (entry: each, bot: bot),
      ];
      // One of them is deeper, or is not known here.
      if (known.isEmpty || known.length < holding.length || list!.more) {
        return FolderWhy(words.holdsSome, words.holdsSomeSays, step: const NameOne());
      }
      if (known case [(:final entry, :final bot)]) {
        final (its, by) = (named(entry.name.value), isolate(bot.name));
        return FolderWhy(
          words.holds(by),
          entry.botId == moves ? words.holdsOwnSays(its) : words.holdsSays(by, its),
          step: const NameOne(),
          by: bot,
        );
      }
      final names = channelEditorWords.who.some([for (final each in known) isolate(each.bot.name)], 3);
      return FolderWhy(
        words.holdsMany(known.length),
        words.holdsManySay(names),
        step: const NameOne(),
        by: known.first.bot,
      );
    case _:
      return null;
  }
}

/// In the place of what the folder has inside, or over it.
class FolderWhyCard extends StatelessWidget {
  const FolderWhyCard(this.why, {super.key});
  final FolderWhy why;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 14),
    child: Semantics(
      container: true,
      liveRegion: true,
      child: WashBox(
        child: Padding(
          padding: const EdgeInsets.all(15),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: 13,
            children: [
              if (why.by case final by?)
                FoldieStill(look: lookOf(by.look), state: FoldieState.idle, name: '', size: 38, decorative: true)
              else
                PicIcon(why.pic, stroke: 1.75, color: context.talk.support),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 4,
                  children: [
                    Text(why.head, style: TextStyles.strong),
                    Text(why.says, style: TextStyles.hint.copyWith(color: context.talk.support)),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
