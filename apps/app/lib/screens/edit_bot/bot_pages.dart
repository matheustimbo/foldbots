import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/memory.dart';
import '../new_bot/work_part.dart';

/// A row of the page that edits a bot, which opens on what it is about.
enum EditFold {
  folder,
  strength,
  acts,
  publishes,
  remove;

  static EditFold of(WorkPart part) => switch (part) {
    WorkPart.strength => strength,
    WorkPart.acts => acts,
    WorkPart.publishes => publishes,
  };

  /// Null: it is not about how the bot works.
  WorkPart? get part => switch (this) {
    strength => WorkPart.strength,
    acts => WorkPart.acts,
    publishes => WorkPart.publishes,
    folder || remove => null,
  };
}

/// From [here] to where [go] leads.
final class Leaving {
  const Leaving(this.here, this.go, {this.isSaving = false, this.savedBut});
  final EditBotRoute here;
  final VoidCallback go;

  /// It goes as soon as the service saved the changes.
  final bool isSaving;

  /// Said then, when something waits for the work of the bot and is not saved.
  final String? savedBut;

  Leaving saves(String? savedBut) => Leaving(here, go, isSaving: true, savedBut: savedBut);
}

/// What the pages that make and edit a bot remember for as long as the space is open. The `BotWatch` writes the first
/// two.
final class BotPages {
  /// The page that was on screen before this one: a page gives the focus back by it.
  AppRoute? last;

  /// Where each bot made since the app started works, for the first look at its conversation.
  final arrived = <BotId, FolderPath>{};

  /// The owner goes from the page that edits a bot, and is asked about the changes. Null: they do not.
  final leaving = ValueNotifier<Leaving?>(null);

  /// The page that edits a bot marks what it cannot be saved without.
  final marksWrong = ValueNotifier(false);

  /// The row that is open on the page that edits a bot.
  final fold = ValueNotifier<EditFold?>(null);

  static BotPages of(BuildContext context) => PageMemory.of(context).one(BotPages.new);
}

/// Goes to the page that edits a bot, with the row [fold] open. [back]: the conversation that it was opened from.
void openBotEdit(BuildContext context, BotId botId, {ChannelId? back, EditFold? fold}) {
  BotPages.of(context).fold.value = fold;
  RouterScope.of(context).go(EditBotRoute(EditPart.all, botId, back: back), beside: context.shellWidth.beside);
}
