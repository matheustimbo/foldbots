// The folders of the computer the bots run on, as the owner goes through them. A path goes from
// their home, with `/` between its names. Pure: the lists that were read in, and what the page shows
// and still has to read out.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'state.dart';
import 'status.dart';
import 'text.dart';

List<String> namesIn(FolderPath path) =>
    path == homeFolder ? const [] : path.value.split('/');
String lastName(FolderPath path) => namesIn(path).lastOrNull ?? '';
FolderPath above(FolderPath path) {
  final names = namesIn(path);
  return names.isEmpty
      ? homeFolder
      : FolderPath(names.sublist(0, names.length - 1).join('/'));
}

/// [name] inside [path], or null when the contract takes no such path.
FolderPath? inside(FolderPath path, String name) =>
    _asPath(path == homeFolder ? name : '${path.value}/$name');

FolderPath? _asPath(String text) {
  try {
    final choice = FolderChoice.fromJson({'kind': 'use', 'path': text});
    return choice is UseFolder ? choice.path : null;
  } on ContractDecodeError {
    return null;
  }
}

/// A path the owner wrote. `~/` and `/` at its ends are theirs to write.
sealed class Written {
  const Written();
}

final class WrittenPath extends Written {
  const WrittenPath(this.path);
  final FolderPath path;
}

/// No path the service shows. [hidden]: it shows nothing under a hidden name.
final class WrittenWrong extends Written {
  const WrittenWrong({required this.hidden, required this.upTo});
  final bool hidden;

  /// The part before what is wrong.
  final FolderPath upTo;
}

final _ends = RegExp(r'^~?/+|/+$');

Written readWritten(String text) {
  final names = [
    for (final name in wellFormed(text).trim().replaceAll(_ends, '').split('/'))
      if (name.trim() case final name when name != '' && name != '~') name,
  ];
  final hidden = names.indexWhere((name) => name.startsWith('.'));
  if (hidden >= 0) {
    return WrittenWrong(
      hidden: true,
      upTo: _asPath(names.sublist(0, hidden).join('/')) ?? homeFolder,
    );
  }
  if (names.isEmpty) return const WrittenPath(homeFolder);
  final path = _asPath(names.join('/'));
  return path == null
      ? const WrittenWrong(hidden: false, upTo: homeFolder)
      : WrittenPath(path);
}

/// Why the folder the owner asked for cannot be opened.
sealed class FolderTrouble {
  const FolderTrouble();
}

final class FolderMissing extends FolderTrouble {
  const FolderMissing(this.name, {this.make});
  final String name;

  /// The path a new folder of that name would have, when what holds it is there.
  final FolderPath? make;
}

final class FolderOfBot extends FolderTrouble {
  const FolderOfBot(this.botId);
  final BotId? botId;
}

enum FolderClosed implements FolderTrouble {
  notAllowed,
  othersCanWrite,
  cannotWork,
}

/// The service said no in words this build does not know, or for no reason of the folder's.
final class FolderRefused extends FolderTrouble {
  const FolderRefused(this.reason);
  final Reason reason;
}

/// What a bot can do in the folder that is open.
sealed class PlaceState {
  const PlaceState();
}

/// As the service says of a folder.
final class PlaceKnown extends PlaceState {
  const PlaceKnown(this.state);
  final FolderStateKnown state;
}

enum PlaceHere implements PlaceState {
  home,

  /// It does not exist, and is made with the bot.
  isNew,
}

/// What the page shows for a path the owner asked for.
final class Place {
  const Place({
    required this.open,
    this.list,
    this.state,
    this.git = false,
    this.trouble,
    this.noContact = false,
    required this.reads,
  });

  /// The folder that is open: the one asked for, or the nearest one above it that can be.
  final FolderPath open;
  final FolderList? list;

  /// Null while that is not known.
  final PlaceState? state;
  final bool git;
  final FolderTrouble? trouble;

  /// The computer gave no answer.
  final bool noContact;

  /// What has to be read, and read again while the page is there.
  final List<FolderPath> reads;
}

bool _isNoContact(Failed? failed) =>
    failed != null &&
    (failed.reason ==
            const Rejected(CommandRejectionKnown.computerUnreachable) ||
        failed.reason == const Rejected(CommandRejectionKnown.busy));

/// The place of a path. The state of a folder is told by the list of the one that holds it, so both
/// are read. [named]: the folders the owner named here, which do not exist yet.
Place placeOf(
  Map<FolderPath, FolderList> folders,
  Written written,
  Set<FolderPath> named,
) {
  final asked = switch (written) {
    WrittenPath(:final path) => path,
    WrittenWrong(:final upTo) => upTo,
  };
  final reads = <FolderPath>[];
  FolderTrouble? trouble = written is WrittenPath
      ? null
      : FolderClosed.notAllowed;
  var at = asked;
  for (;;) {
    if (named.contains(at)) {
      return Place(
        open: at,
        list: const FolderList(more: false),
        state: PlaceHere.isNew,
        trouble: trouble,
        reads: reads,
      );
    }
    if (at == homeFolder) {
      final list = folders[homeFolder];
      return Place(
        open: homeFolder,
        list: list,
        state: PlaceHere.home,
        trouble: trouble,
        noContact: _isNoContact(list?.failed),
        reads: reads..add(homeFolder),
      );
    }
    final parent = above(at);
    final holder = folders[parent];
    if (!named.contains(parent)) reads.add(parent);
    if (_isNoContact(holder?.failed)) {
      return Place(open: at, trouble: trouble, noContact: true, reads: reads);
    }
    final entry = holder?.folders.find((f) => f.name.value == lastName(at));
    if (entry == null && !_isRead(holder)) {
      return Place(open: at, trouble: trouble, reads: reads);
    }
    final state = entry?.state;
    if (entry != null &&
        state is FolderStateKnown &&
        state != FolderStateKnown.takenByBot) {
      reads.add(at);
      final list = folders[at];
      final failed = list?.failed;
      // It was in the list, and cannot be opened: gone, or closed, since.
      if (failed != null && !_isNoContact(failed)) {
        trouble ??= _troubleOf(failed, at);
        at = parent;
        continue;
      }
      return Place(
        open: at,
        list: list,
        state: PlaceKnown(state),
        git: entry.git,
        trouble: trouble,
        noContact: failed != null,
        reads: reads,
      );
    }
    final failed = holder?.failed;
    if (entry != null) {
      trouble ??= state == FolderStateKnown.takenByBot
          ? FolderOfBot(entry.botId)
          : const FolderRefused(Rejected(CommandRejectionKnown.folderRefused));
    } else if (failed == null ||
        failed.folderProblem == FolderProblemKnown.missing) {
      final canMake = at == asked && failed == null && parent != homeFolder;
      trouble ??= FolderMissing(lastName(at), make: canMake ? at : null);
    } else {
      trouble ??= _troubleOf(
        failed,
        parent,
      ); // whether it is there is not known
    }
    at = parent;
  }
}

/// Every folder of the list is held, or it cannot be read.
bool _isRead(FolderList? list) =>
    list != null && (!list.more || list.failed != null);

FolderTrouble _troubleOf(Failed failed, FolderPath path) =>
    switch (failed.folderProblem) {
      FolderProblemKnown.missing => FolderMissing(lastName(path)),
      FolderProblemKnown.takenByBot => FolderOfBot(failed.botId),
      FolderProblemKnown.notAllowed => FolderClosed.notAllowed,
      FolderProblemKnown.othersCanWrite => FolderClosed.othersCanWrite,
      FolderProblemKnown.cannotWork => FolderClosed.cannotWork,
      _ => FolderRefused(failed.reason),
    };

enum NameWrong { empty, hidden, exists, impossible }

/// A name the owner gives a folder that is to be made inside [path]: the path it gets, or what is
/// wrong with it.
({FolderPath? path, NameWrong? wrong}) nameFolder(
  FolderPath path,
  String name,
  Iterable<String> there,
) {
  final clean = wellFormed(name).trim();
  if (clean == '') return (path: null, wrong: NameWrong.empty);
  if (clean.startsWith('.')) return (path: null, wrong: NameWrong.hidden);
  if (there.any((n) => n.toLowerCase() == clean.toLowerCase())) {
    return (path: null, wrong: NameWrong.exists);
  }
  final made = clean.contains('/') ? null : inside(path, clean);
  return (path: made, wrong: made == null ? NameWrong.impossible : null);
}
