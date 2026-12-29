// What a service does of a command, by its version and by the parts of version 5, 6, 7 and 8 that it names.
// The contract's own cases say the same (`offers` in crates/client-contract/cases.json). Pure.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'read.dart';
import 'state.dart';
import 'update.dart' show updatesSince;

/// What the command takes. Null: a service of version 5 does it whatever it names.
List<AbilityKnown>? _needs(Command command) => switch (command) {
  MakeBot(:final folder, :final acts, :final publishes) => [
    AbilityKnown.makeBots,
    ..._ofFolder(folder),
    ..._ofWork(acts, publishes),
  ],
  EditBot(:final folder, :final acts, :final publishes) => [
    if (command.name != null ||
        command.job != null ||
        command.look != null ||
        command.strength != null ||
        acts != null ||
        publishes != null)
      AbilityKnown.editBots,
    if (folder != null) ...[AbilityKnown.changeFolder, ..._ofFolder(folder)],
    ..._ofWork(acts, publishes),
  ],
  ReadFolders() || ReadBotSettings() => const [AbilityKnown.makeBots],
  PauseBot() || ResumeBot() => const [AbilityKnown.pauseBots],
  RemoveBot() || ReadRemovedBots() => const [AbilityKnown.removeBots],
  MakeChannel() ||
  EditChannel() ||
  RemoveChannel() => const [AbilityKnown.channels],
  MakeSpace() || RenameSpace() || RemoveSpace() => const [AbilityKnown.spaces],
  PostMessage(:final attachments) when attachments.isNotEmpty => const [
    AbilityKnown.attachments,
  ],
  _ => null,
};

List<AbilityKnown> _ofFolder(FolderChoice folder) => [
  if (folder is UseFolder) AbilityKnown.existingFolders,
];

List<AbilityKnown> _ofWork(Acts? acts, Publishes? publishes) => [
  if (acts == ActsKnown.asksFirst) AbilityKnown.asksFirst,
  if (publishes == PublishesKnown.onItsOwn) AbilityKnown.publishOnItsOwn,
];

/// The first contract version that knows a task.
const tasksSince = 7;

/// The first contract version that knows a routine.
const routinesSince = 8;

/// Whether the service does what the command asks. One of an older version ends the connection over
/// a command that it cannot read.
bool takes(ClientState state, Command command) {
  final isOfUpdate = switch (command) {
    CommandLookForUpdate() ||
    StartUpdate() ||
    LeaveUpdate() ||
    DismissUpdateNotice() => true,
    _ => false,
  };
  if (isOfUpdate) {
    // A notice outlives the updater, so to dismiss it takes no ability.
    return (state.serviceVersion ?? 0) >= updatesSince &&
        (command is DismissUpdateNotice || offers(state, AbilityKnown.updates));
  }
  if (command is ReadTasks || command is ReadTask || command is CancelTask) {
    return (state.serviceVersion ?? 0) >= tasksSince &&
        offers(state, AbilityKnown.tasks);
  }
  final isOfRoutines = switch (command) {
    ReadRoutines() ||
    ReadRoutineRuns() ||
    CreateRoutine() ||
    ChangeRoutine() ||
    PauseRoutine() ||
    ResumeRoutine() ||
    RunRoutine() ||
    RemoveRoutine() ||
    DismissRoutineNotice() => true,
    _ => false,
  };
  if (isOfRoutines) {
    return (state.serviceVersion ?? 0) >= routinesSince &&
        offers(state, AbilityKnown.routines);
  }
  final abilities = _needs(command);
  if (abilities != null) return abilities.every((a) => offers(state, a));
  final isOf5 = switch (command) {
    NoticeBots() || ReadFolderNotices() || ReadRemovedBotNotices() => true,
    PostMessage(:final to) => to != null,
    _ => false,
  };
  return !isOf5 || (state.serviceVersion ?? 0) >= abilitiesSince;
}
