// A bot that the owner changes: what they changed, what of it waits while the bot works, and the
// command it becomes. What they did not touch is not held here, so that it follows what the service
// says. Pure.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'bots.dart';
import 'collections.dart';
import 'offers.dart';
import 'read.dart';
import 'state.dart';

/// After a connection ended, the computer may still be at what was asked on it: only this long
/// after, in ms, does what is not there say that it was not done. It is the 20 seconds in which the
/// contract has the service answer, and some for the news to get here.
const lostAnswerMs = 22000;

const _atWork = {
  BotActivityKnown.thinking,
  BotActivityKnown.working,
  BotActivityKnown.writing,
  BotActivityKnown.awaitingApproval,
  BotActivityKnown.asking,
};

/// Its activity is one that keeps its folder, its strength and how it acts from changing. One that
/// this build cannot name is still an activity.
bool isAtWork(Bot bot) =>
    bot.activity is BotActivityUnknown || _atWork.contains(bot.activity);

/// Its folder was deleted, moved or given another name on the computer: it works again there or in
/// another.
bool isWithoutFolder(Bot bot) => bot.trouble == BotTroubleKnown.folderGone;

/// What it is sent waits, for as long as the owner does nothing about it.
bool holdsMessages(Bot bot) => bot.paused == true || isWithoutFolder(bot);

bool _isOwners(Bot bot) => bot.madeInFile != true;
bool mayEdit(ClientState state, Bot bot) =>
    _isOwners(bot) && offers(state, AbilityKnown.editBots);
bool mayMove(ClientState state, Bot bot) =>
    _isOwners(bot) && offers(state, AbilityKnown.changeFolder);
bool mayRemove(ClientState state, Bot bot) =>
    _isOwners(bot) && offers(state, AbilityKnown.removeBots);

/// One written in a file on the computer too.
bool mayPause(ClientState state) => offers(state, AbilityKnown.pauseBots);

/// There is something to do on the page that edits it.
bool hasEditPage(ClientState state, Bot bot) =>
    mayEdit(state, bot) || mayMove(state, bot) || mayRemove(state, bot);

/// There is something to do from the bot's row, other than to open its conversation.
bool hasRowMenu(ClientState state, Bot bot) =>
    mayPause(state) || hasEditPage(state, bot);

BotSettings? _settingsOf(ClientState state, BotId botId) =>
    state.settings[botId]?.settings;

/// What the owner changed that is not already so.
BotChanges changesOf(ClientState state, BotEdit edit) {
  final bot = botById(state, edit.botId);
  if (bot == null) return const BotChanges();
  final BotChanges(:look, :name, :job, :folder, :strength, :acts, :publishes) =
      edit.changes;
  final now = _settingsOf(state, edit.botId);
  return BotChanges(
    look: look == null || sameLook(look, bot.look) ? null : look,
    name: name == null || tidy(name) == bot.name ? null : name,
    job: job == null || tidy(job) == (bot.job ?? '') ? null : job,
    folder: folder?.path == now?.folder ? null : folder,
    strength: strength == now?.strength ? null : strength,
    acts: acts == now?.acts ? null : acts,
    publishes: publishes == now?.publishes ? null : publishes,
  );
}

/// The owner has changes on the page that were not saved.
bool hasBotEdit(ClientState state) => switch (state.edit) {
  null => false,
  final edit => !changesOf(state, edit).isEmpty,
};

/// What the pages show of the bot: as the owner changed it, or as it is. Null work or folder: not
/// known yet.
typedef Edited = ({
  Bot bot,
  Look look,
  String name,
  String job,
  FolderPath? folder,
  Work? work,
});

Edited? editedOf(ClientState state, BotEdit edit) {
  final bot = botById(state, edit.botId);
  if (bot == null) return null;
  final now = _settingsOf(state, edit.botId);
  final changes = edit.changes;
  return (
    bot: bot,
    look: changes.look ?? bot.look,
    name: changes.name ?? bot.name,
    job: changes.job ?? bot.job ?? '',
    folder: changes.folder?.path ?? now?.folder,
    work: now == null
        ? null
        : (
            strength: changes.strength ?? now.strength,
            acts: changes.acts ?? now.acts,
            publishes: changes.publishes ?? now.publishes,
          ),
  );
}

const _locked = {BotPart.folder, BotPart.strength, BotPart.acts};

/// The first part that waits for the bot to stop, or null when all of it can be saved now.
BotPart? waitsIn(Bot bot, BotChanges changes) {
  if (!isAtWork(bot)) return null;
  if (changes.folder != null) return BotPart.folder;
  if (changes.strength != null) return BotPart.strength;
  return changes.acts != null ? BotPart.acts : null;
}

/// What can be saved now: what waits for the bot to stop is set aside.
BotChanges readyIn(Bot bot, BotChanges changes) =>
    isAtWork(bot) ? changes.without(_locked) : changes;

/// What a command that is on its way asked for, as the page had it.
BotChanges changesAsked(EditBot command) => BotChanges(
  look: command.look,
  name: command.name,
  job: command.job,
  folder: switch (command.folder) {
    MakeFolder(:final path) => PlacePick(path, isNew: true),
    UseFolder(:final path) => PlacePick(path, isNew: false),
    _ => null,
  },
  strength: command.strength,
  acts: command.acts,
  publishes: command.publishes,
);

/// What the page still holds once the changes of the command were saved: what was set aside. Null:
/// nothing, and the page gives way.
BotEdit? leftAfter(ClientState state, EditBot command) {
  final edit = state.edit;
  if (edit == null || edit.botId != command.botId) return edit;
  final asked = {
    if (command.look != null) BotPart.look,
    if (command.name != null) BotPart.name,
    if (command.job != null) BotPart.job,
    if (command.folder != null) BotPart.folder,
    if (command.strength != null) BotPart.strength,
    if (command.acts != null) BotPart.acts,
    if (command.publishes != null) BotPart.publishes,
  };
  final changes = changesOf(
    state,
    BotEdit(edit.botId, edit.changes.without(asked)),
  );
  return changes.isEmpty ? null : BotEdit(edit.botId, changes);
}

/// What stops the changes, as far as this client can tell. The bot's own name is free for it.
List<Wrong> wrongInEdit(ClientState state, BotEdit edit) {
  final BotChanges(:name, :job) = changesOf(state, edit);
  final holder = name == null ? null : nameHolder(state, name, but: edit.botId);
  return [
    if (name != null && !isGiven(name))
      const WrongMissing(BotField.name)
    else if (holder != null)
      WrongTaken(holder),
    if (job != null && !isGiven(job)) const WrongMissing(BotField.job),
  ];
}

/// The command that saves the changes, with nothing in it that the owner left as it was. What waits
/// for the bot to stop is not in it. Null when there is nothing to save, or something stops it.
EditBot? editCommand(ClientState state, BotEdit edit) {
  final bot = botById(state, edit.botId);
  if (bot == null) return null;
  final changes = readyIn(bot, changesOf(state, edit));
  if (changes.isEmpty || wrongInEdit(state, edit).isNotEmpty) return null;
  final BotChanges(:name, :job) = changes;
  return EditBot(
    botId: edit.botId,
    name: name == null ? null : tidy(name),
    job: job == null ? null : tidy(job),
    look: changes.look,
    folder: changes.folder?.choice,
    acts: changes.acts,
    publishes: changes.publishes,
    strength: changes.strength,
  );
}

/// The service would do it.
bool canSave(ClientState state, EditBot command) => takes(state, command);

/// How the bot works once the service took the command.
BotSettings settingsAfter(BotSettings settings, EditBot command) => BotSettings(
  folder: switch (command.folder) {
    MakeFolder(:final path) || UseFolder(:final path) => path,
    _ => settings.folder,
  },
  strength: command.strength ?? settings.strength,
  acts: command.acts ?? settings.acts,
  publishes: command.publishes ?? settings.publishes,
);

/// Whether the bot is as a command asked. `unread`: the service was not asked yet how the bot
/// works. `unreadable`: it does not say.
enum AsAsked { yes, no, unread, unreadable }

AsAsked isAsAsked(ClientState state, EditBot command) {
  final left = changesOf(state, BotEdit(command.botId, changesAsked(command)));
  if (left.look != null || left.name != null || left.job != null) {
    return AsAsked.no;
  }
  if (left.isEmpty) return AsAsked.yes;
  final read = state.settings[command.botId];
  if (!offers(state, AbilityKnown.makeBots) || read?.reason != null) {
    return AsAsked.unreadable;
  }
  return read == null || read.isStale ? AsAsked.unread : AsAsked.no;
}

// A bot that has not answered

/// This long with no sign of the bot after the owner wrote, the page says what may be wrong. A
/// choice of the design, still to be measured.
const silentMs = 2 * 60000;

const _saysWhy = {
  BotActivityKnown.paused,
  BotActivityKnown.error,
  BotActivityKnown.rateLimited,
};

/// Since when the bot of a conversation is silent, in ms, or null when it is not, or cannot answer
/// now for a reason the app already says. The contract has no word for it: a bot that takes long,
/// one that read the message and had nothing to say, and one whose login ended look the same.
int? silentSince(ClientState state, Bot bot, ChannelId channelId) {
  if (!offers(state, AbilityKnown.makeBots) ||
      state.status != ConnectionStatus.live ||
      state.computerAway) {
    return null;
  }
  if (bot.paused == true ||
      bot.trouble != null ||
      _saysWhy.contains(bot.activity) ||
      isAtWork(bot)) {
    return null;
  }
  final last = channelById(state, channelId)?.lastMessage;
  if (last?.author is! PersonAuthor ||
      state.requests.find((r) => r.botId == bot.botId) != null) {
    return null;
  }
  final at = instantOf(last?.sentAt);
  if (at == null) return null;
  final sign = state.signs[bot.botId];
  return sign != null && sign >= at ? null : at;
}
