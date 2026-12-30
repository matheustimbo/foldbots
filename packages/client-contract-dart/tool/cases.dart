// The rules no frame carries, against cases.json: which texts are blank, which close reasons this
// build knows, which devices are left when one is removed, which have an author the list does not
// hold, what a client says of a link that ended while it was away, what it does with the answer to
// `makeDeviceLink`, which commands it may send to a service, and which bots answer a message. The
// devices, the replies, and the commands are read with the generated decoder.
//
//   dart run tool/cases.dart <cases.json>

import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// The list after [named] is removed: without it, and what it authorised under its own author, which
/// says so in a list that tells (version 5).
List<Device> left(List<Device> devices, String named) {
  final author = devices.firstWhere((d) => d.clientId.value == named).addedBy;
  return [
    for (final d in devices)
      if (d.clientId.value != named)
        Device(
          clientId: d.clientId,
          name: d.name,
          addedAt: d.addedAt,
          lastSeenAt: d.lastSeenAt,
          way: d.way,
          noticed: d.noticed,
          addedBy: d.addedBy?.value == named ? author : d.addedBy,
          authorRemoved: d.addedBy?.value == named && d.authorRemoved != null
              ? true
              : d.authorRemoved,
        ),
  ];
}

/// The devices whose author the list does not have.
List<String> ofUnknownAuthor(List<Device> devices) {
  final ids = {for (final d in devices) d.clientId.value};
  return [
    for (final d in devices)
      if (d.addedBy case final by? when !ids.contains(by.value))
        d.clientId.value,
  ];
}

/// Every device under its author, as a view draws the list: an author before those it authorised,
/// and each device once.
List<String> view(List<Device> devices) {
  final unknown = ofUnknownAuthor(devices);
  final shown = <String>{};
  void walk(String id) {
    if (!shown.add(id)) return;
    for (final d in devices) {
      if (d.addedBy?.value == id) walk(d.clientId.value);
    }
  }

  for (final d in devices) {
    if (d.addedBy == null || unknown.contains(d.clientId.value)) {
      walk(d.clientId.value);
    }
  }
  // What no top leads to: a loop.
  for (final d in devices) {
    walk(d.clientId.value);
  }
  return [...shown];
}

/// What the client [me] says of a link that ended while it was away: it held the list [before]
/// when it made the link, and reads the list [after].
String ofEndedLink(String me, List<Device> before, List<Device> after) {
  Set<String> mine(List<Device> devices) => {
    for (final d in devices)
      if (d.addedBy?.value == me) d.clientId.value,
  };
  final listed = {for (final d in before) d.clientId.value};
  final added = mine(after).difference(listed).isNotEmpty;
  final kept = mine(after).containsAll(mine(before));
  return added && kept ? 'used' : 'over';
}

/// What a client does with the answer to `makeDeviceLink`, by whether the owner still waits.
String next(Reply reply, bool waiting) => switch (reply) {
  DeviceLinkMade() => waiting ? 'show' : 'endLink',
  _ when !waiting => 'nothing',
  CommandAccepted() => 'makeAnother',
  CommandRejected(reason: CommandRejectionKnown.busy) => 'sendAgain',
  _ => 'sayWhy',
};

/// What a command takes of the service, or null when one older than version 5 does it too.
List<Ability>? takes(Command command) {
  List<Ability> chosen(
    FolderChoice? folder,
    Acts? acts,
    Publishes? publishes,
  ) => [
    if (folder is UseFolder) AbilityKnown.existingFolders,
    if (acts == ActsKnown.asksFirst) AbilityKnown.asksFirst,
    if (publishes == PublishesKnown.onItsOwn) AbilityKnown.publishOnItsOwn,
  ];
  return switch (command) {
    ReadFolders() || ReadBotSettings() => [AbilityKnown.makeBots],
    MakeBot(:final folder, :final acts, :final publishes) => [
      AbilityKnown.makeBots,
      ...chosen(folder, acts, publishes),
    ],
    EditBot(:final folder, :final acts, :final publishes) => [
      if ([
        command.name,
        command.job,
        command.look,
        acts,
        publishes,
        command.strength,
      ].any((given) => given != null))
        AbilityKnown.editBots,
      if (folder != null) AbilityKnown.changeFolder,
      ...chosen(folder, acts, publishes),
    ],
    PauseBot() || ResumeBot() => [AbilityKnown.pauseBots],
    RemoveBot() || ReadRemovedBots() => [AbilityKnown.removeBots],
    MakeChannel() ||
    EditChannel() ||
    RemoveChannel() => [AbilityKnown.channels],
    MakeSpace() || RenameSpace() || RemoveSpace() => [AbilityKnown.spaces],
    NoticeBots() ||
    ReadFolderNotices() ||
    ReadRemovedBotNotices() ||
    DismissUpdateNotice() => [],
    CommandLookForUpdate() ||
    StartUpdate() ||
    LeaveUpdate() => [AbilityKnown.updates],
    ReadTasks() || ReadTask() || CancelTask() => [AbilityKnown.tasks],
    ReadRoutines() ||
    ReadRoutineRuns() ||
    CreateRoutine() ||
    ChangeRoutine() ||
    PauseRoutine() ||
    ResumeRoutine() ||
    RunRoutine() ||
    RemoveRoutine() ||
    DismissRoutineNotice() => [AbilityKnown.routines],
    PostMessage(:final attachments) when attachments.isNotEmpty => [
      AbilityKnown.attachments,
    ],
    PostMessage(:final to?) when to.isNotEmpty => [],
    _ => null,
  };
}

/// The version that brought a command that takes something.
int since(Command command) => switch (command) {
  CommandLookForUpdate() ||
  StartUpdate() ||
  LeaveUpdate() ||
  DismissUpdateNotice() => 6,
  ReadTasks() || ReadTask() || CancelTask() => 7,
  ReadRoutines() ||
    ReadRoutineRuns() ||
    CreateRoutine() ||
    ChangeRoutine() ||
    PauseRoutine() ||
    ResumeRoutine() ||
    RunRoutine() ||
    RemoveRoutine() ||
    DismissRoutineNotice() => 8,
  _ => 5,
};

/// Whether a client sends [command] to a service of [version] that lists [abilities].
bool offered(Command command, int version, List<Ability> abilities) =>
    switch (takes(command)) {
      null => true,
      final taken =>
        version >= since(command) && taken.every(abilities.contains),
    };

/// The bots of a channel that answer a message for [to], or why it is refused.
Object hearing(List<String> botIds, List<String> to) {
  if (botIds.isEmpty) return 'notFound';
  if (to.toSet().length < to.length || !to.every(botIds.contains)) {
    return 'invalid';
  }
  return to.isEmpty ? botIds : botIds.where(to.contains).toList();
}

/// What the owner can press on the page of updates.
List<String> presses(List<Ability> abilities, Update? update) {
  if (update == null || !abilities.contains(AbilityKnown.updates)) return [];
  return switch (update.phase) {
    UpdatePhaseKnown.idle => [
      'look',
      if (update.offer case final offer? when offer.needsComputer == null)
        'start',
    ],
    UpdatePhaseKnown.fetching || UpdatePhaseKnown.building => ['leave'],
    UpdatePhaseKnown.looking ||
    UpdatePhaseKnown.leaving ||
    UpdatePhaseKnown.changing ||
    UpdatePhaseUnknown() => [],
  };
}

/// Whether a bot waits for the owner. It stops too when the version changes.
bool isWaiting(BotActivity activity) =>
    activity == BotActivityKnown.awaitingApproval ||
    activity == BotActivityKnown.asking;

/// Whether a bot is at work, and stops in the middle when the version changes now.
bool isAtWork(BotActivity activity) => switch (activity) {
  _ when isWaiting(activity) => false,
  BotActivityKnown.idle ||
  BotActivityKnown.done ||
  BotActivityKnown.paused ||
  BotActivityKnown.error ||
  BotActivityKnown.rateLimited => false,
  _ => true,
};

/// A page of the folders inside one whose folders are [names], and whether there are more.
(List<String>, bool) folderPage(
  List<String> names, {
  required bool home,
  required String? after,
  required int size,
}) {
  final others = [
    for (final name in names)
      if (!home || name != 'FoldBots') name,
  ];
  final list = switch (after) {
    final last? => others.sublist(others.indexOf(last) + 1),
    null => [if (home) 'FoldBots', ...others],
  };
  return (list.take(size).toList(), list.length > size);
}

void main(List<String> args) {
  if (args.length != 1) {
    stderr.writeln('usage: dart run tool/cases.dart <cases.json>');
    exit(2);
  }
  final cases =
      jsonDecode(File(args.single).readAsStringSync()) as Map<String, Object?>;
  final blank = (cases['blank']! as List<Object?>).cast<Map<String, Object?>>();
  final reasons = cases['closeReasons']! as Map<String, Object?>;
  final known = (reasons['known']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final removals = (cases['removals']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final authors = (cases['authors']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final links = (cases['openLinks']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final answers = (cases['linkAnswers']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final offers = (cases['offers']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final hearers = (cases['hearers']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final folderPages = (cases['folderPages']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final updatePages = (cases['updatePages']! as List<Object?>)
      .cast<Map<String, Object?>>();
  final botsAtWork = (cases['botsAtWork']! as List<Object?>)
      .cast<Map<String, Object?>>();
  List<String> ids(Object? list) =>
      (list as List<Object?>? ?? const []).cast<String>();
  List<Device> devicesOf(Object? list) => [
    for (final d in list! as List<Object?>) Device.fromJson(d),
  ];
  final wrong = <String>[
    if ([
      blank,
      known,
      removals,
      authors,
      links,
      answers,
      offers,
      hearers,
      folderPages,
      updatePages,
      botsAtWork,
    ].any((list) => list.isEmpty))
      'no case',
    for (final one in blank)
      if (isBlank(one['text']! as String) != one['blank'])
        'blank ${jsonEncode(one['text'])}',
    for (final one in known)
      if (CloseReason.fromJson(one['reason']) is! CloseReasonKnown)
        'known ${one['reason']}',
    for (final reason in reasons['unknown']! as List<Object?>)
      if (CloseReason.fromJson(reason) is! CloseReasonUnknown)
        'unknown $reason',
    for (final one in removals)
      if (jsonEncode(
            left(devicesOf(one['devices']), one['remove']! as String),
          ) !=
          jsonEncode(devicesOf(one['left'])))
        'removal: ${one['about']}',
    for (final one in authors)
      if (jsonEncode(ofUnknownAuthor(devicesOf(one['devices']))) !=
          jsonEncode(one['unknownAuthor']))
        'author: ${one['about']}',
    for (final one in authors)
      if (jsonEncode(view(devicesOf(one['devices']))..sort()) !=
          jsonEncode(
            [for (final d in devicesOf(one['devices'])) d.clientId.value]
              ..sort(),
          ))
        'view: ${one['about']}',
    for (final one in links)
      if (ofEndedLink(
            one['me']! as String,
            devicesOf(one['before']),
            devicesOf(one['after']),
          ) !=
          one['then'])
        'link: ${one['about']}',
    for (final one in answers)
      if (next(Reply.fromJson(one['reply']), one['waiting']! as bool) !=
          one['then'])
        'answer: ${one['about']}',
    for (final one in offers)
      if (offered(Command.fromJson(one['command']), one['version']! as int, [
            for (final ability in ids(one['abilities']))
              Ability.fromJson(ability),
          ]) !=
          one['offered'])
        'offer: ${one['about']}',
    for (final one in hearers)
      if (jsonEncode(hearing(ids(one['botIds']), ids(one['to']))) !=
          jsonEncode(one['then']))
        'hearers: ${one['about']}',
    for (final one in folderPages)
      if (folderPage(
            ids(one['names']),
            home: one['home']! as bool,
            after: one['after'] as String?,
            size: one['size']! as int,
          )
          case (final page, final more)
          when jsonEncode(page) != jsonEncode(one['then']) ||
              more != one['more'])
        'folders: ${one['about']}',
    for (final one in updatePages)
      if (jsonEncode(
            presses(
              ids(one['abilities']).map(Ability.fromJson).toList(),
              switch (one['update']) {
                null => null,
                final update => Update.fromJson(update),
              },
            ),
          ) !=
          jsonEncode(one['then']))
        'updates: ${one['about']}',
    for (final one in botsAtWork)
      if (ids(one['activities']).map(BotActivity.fromJson).toList()
          case final activities
          when jsonEncode({
                'working': activities.where(isAtWork).length,
                'waiting': activities.where(isWaiting).length,
              }) !=
              jsonEncode(one['then']))
        'at work: ${one['about']}',
  ];
  if (wrong.isNotEmpty) {
    stderr.writeln('FAIL dart cases: ${wrong.join(', ')}');
    exit(1);
  }
  print(
    '   ok: dart agrees on ${blank.length} texts, ${known.length} close reasons, '
    '${removals.length} removals, ${authors.length} lists of authors, '
    '${links.length} links that ended, ${answers.length} answers to makeDeviceLink, '
    '${offers.length} commands offered or not, ${hearers.length} lists of who answers, '
    '${folderPages.length} pages of folders, ${updatePages.length} pages of updates, '
    'and ${botsAtWork.length} counts of bots at work',
  );
}
