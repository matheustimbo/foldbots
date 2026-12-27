import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../words/channel_editor_pt_br.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';

/// What the pages that make and edit a bot say of what they were told, and of what stopped them.

/// One of the ideas for what a bot does, when the owner took it or wrote the same.
({String name, String does, List<String> requests})? ideaOf(String job) =>
    t.newBot.job.ideas.where((idea) => sameName(idea.name, job)).firstOrNull;

/// One of the owner's names, inside a sentence.
String named(String name) => isolate(displayName(name));

String _taken(NameHolder? holder) => switch (holder) {
  null => t.refusal(CommandRejectionKnown.nameTaken),
  (by: HolderKind.bot, :final name) => t.newBot.wrong.taken.bot(named(name)),
  (by: HolderKind.channel, :final name) => t.newBot.wrong.taken.channel(named(name)),
  (by: HolderKind.space, :final name) => t.newBot.wrong.taken.space(named(name)),
};

/// What the form says under a field that stops the owner.
String wrongText(Wrong wrong, MakePage page) {
  final first = page == MakePage.guided;
  final words = t.newBot.wrong;
  return switch (wrong) {
    WrongTaken(:final holder) => _taken(holder),
    WrongMissing(field: BotField.name) => first ? words.name.first : words.name.quick,
    WrongMissing(field: BotField.job) => first ? words.job.first : words.job.quick,
    WrongMissing(field: BotField.folder) => words.folder,
  };
}

/// Why a folder does not serve. [bot]: who works there, when this client knows them.
String folderText(FolderProblem? why, String? bot) => switch (why) {
  FolderProblemKnown.takenByBot when bot != null => t.folders.takenBy(isolate(bot)),
  final FolderProblemKnown why => t.folders.wrong(why),
  _ => t.refusal(CommandRejectionKnown.folderRefused),
};

/// What stopped a bot from being made or saved: by which field it is said, or what to do about it.
typedef Stopped = ({BotField? field, String says, String what});

const _unreachable = Rejected(CommandRejectionKnown.computerUnreachable);

/// Why something was not done to a bot. A computer that did not answer is the same to the owner as a service that did
/// not.
String notDone(Reason reason) => whyNot(reason == _unreachable ? Unheard.noAnswer : reason);

String? _holder(ClientState state, Failed failed) => switch (failed.botId) {
  null => null,
  final botId => botById(state, botId)?.name,
};

/// What the service's refusal of a bot says.
Stopped failedText(ClientState state, MakeBot asked, Failed failed, MakePage page) {
  final words = t.newBot.failed;
  final first = page == MakePage.guided;
  final holder = _holder(state, failed);
  final kept = first ? words.kept.first : words.keptToo;
  final removes = offers(state, AbilityKnown.removeBots);
  return switch (failed.reason) {
    Rejected(rejection: CommandRejectionKnown.nameTaken) => (
      field: BotField.name,
      says: _taken(holder == null ? nameHolder(state, asked.name) : (by: HolderKind.bot, name: holder)),
      what: '',
    ),
    Rejected(rejection: CommandRejectionKnown.folderRefused) => (
      field: BotField.folder,
      says: offers(state, AbilityKnown.existingFolders) ? folderText(failed.folderProblem, holder) : words.onlyFolder,
      what: '',
    ),
    _unreachable => (
      field: null,
      says: first ? words.noContact.first : words.noContact.quick,
      what: first ? '${words.kept.first} ${words.isItOn.first}' : '${words.kept.quick} ${words.isItOn.quick}',
    ),
    Rejected(rejection: CommandRejectionKnown.computerFull) => (
      field: null,
      says: whyNot(failed.reason),
      what: removes ? '$kept ${words.full}' : kept,
    ),
    Rejected(rejection: CommandRejectionKnown.tooMany) => (
      field: null,
      says: words.noRoom,
      what: removes ? '$kept ${words.noRoomDo}' : kept,
    ),
    Rejected(rejection: CommandRejectionKnown.notOffered) => (field: null, says: words.notOffered, what: kept),
    Rejected(rejection: CommandRejectionKnown.notFound) => (field: null, says: words.noSpace, what: kept),
    _ => (field: null, says: whyNot(failed.reason), what: kept),
  };
}

FolderPath? _pathOf(FolderChoice? choice) => switch (choice) {
  UseFolder(:final path) || MakeFolder(:final path) => path,
  _ => null,
};

/// What the service's refusal of the changes says.
Stopped failedEditText(ClientState state, EditBot asked, Failed failed) {
  final words = t.editBot;
  final holder = _holder(state, failed);
  return switch (failed.reason) {
    Rejected(rejection: CommandRejectionKnown.nameTaken) => (
      field: BotField.name,
      says: _taken(
        holder == null ? nameHolder(state, asked.name ?? '', but: asked.botId) : (by: HolderKind.bot, name: holder),
      ),
      what: '',
    ),
    Rejected(rejection: CommandRejectionKnown.folderRefused) => (
      field: BotField.folder,
      says: switch ((failed.folderProblem, holder, _pathOf(asked.folder))) {
        (FolderProblemKnown.takenByBot, final holder?, final path?) => channelEditorWords.folder.usesNow(
          isolate(holder),
          named(lastName(path)),
        ),
        _ => folderText(failed.folderProblem, holder),
      },
      what: channelEditorWords.folder.notSaved(
        more: [
          asked.name,
          asked.job,
          asked.look,
          asked.strength,
          asked.acts,
          asked.publishes,
        ].any((each) => each != null),
      ),
    ),
    Rejected(rejection: CommandRejectionKnown.noticesFull) => (
      field: null,
      says: words.noticesFull,
      what: words.failed,
    ),
    Unheard.neverKnown => (field: null, says: words.neverKnown, what: words.checkFirst),
    _unreachable ||
    Unheard.noAnswer => (field: null, says: notDone(failed.reason), what: '${words.failed} ${words.isItOn}'),
    _ => (field: null, says: whyNot(failed.reason), what: words.failed),
  };
}

/// What a question is about, inside a sentence.
String thingOf(MakeStep step) => switch (step) {
  MakeStep.look => t.newBot.things.look,
  MakeStep.name => t.newBot.things.name,
  MakeStep.job => t.newBot.things.job,
  MakeStep.folder => t.newBot.things.folder,
  MakeStep.rest => '',
};

/// The name of the bot inside a sentence, or null while there is none that fits in one.
String? spokenOf(BotDraft draft) => switch (spokenInDraft(draft)) {
  null => null,
  final name => named(name),
};
