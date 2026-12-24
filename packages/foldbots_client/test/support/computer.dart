// The folders of the computer the bots run on, for the stand-in service: an example of a home, and
// what the service says of each folder. The port of apps/web/mock/computer.ts.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/collections.dart';

/// Where bots get their folders. The list of the home has it before it exists too.
const _botsFolder = 'FoldBots';

/// The folders in a page: the contract's most.
const foldersPage = 96;

final class _Folder {
  _Folder({this.isGit = false, this.isOpenOnly = false});
  final folders = <String, _Folder>{};
  final bool isGit;

  /// The service never lets a bot work in it, and the owner may open it.
  final bool isOpenOnly;
}

/// Where a bot was put, or why it was not.
typedef Placed = ({FolderPath? path, CommandRejected? refused});

final class FakeComputer {
  FakeComputer(Map<BotId, String> places, List<String> more) {
    [
      'Documentos/Contratos',
      'Documentos/Textos das salas',
      'Downloads',
      'Imagens/Jardim',
      'Projetos/cartazes',
      'Projetos/contas-da-mostra',
      'Projetos/ferramentas/etiquetas',
      'Projetos/site-da-mostra',
      ...more,
      ...places.values,
    ].forEach(_make);
    _bots.addAll({
      for (final MapEntry(:key, :value) in places.entries)
        key: FolderPath(value),
    });
    _at(['Projetos'])!.folders
      ..['ferramentas'] = _Folder(isOpenOnly: true)
      ..['loja-da-mostra'] = _Folder(isGit: true);
  }

  final _home = _Folder();
  final _bots = <BotId, FolderPath>{};

  FolderPath? folderOf(BotId id) => _bots[id];
  void leave(BotId id) => _bots.remove(id);

  Reply read(FolderPath? path, FolderName? after) {
    final names = path == null ? const <String>[] : path.value.split('/');
    if (names.any((n) => n.startsWith('.'))) {
      return _refused(FolderProblemKnown.notAllowed);
    }
    final open = _at(names);
    if (open == null) return _refused(FolderProblemKnown.missing);
    final all = [
      if (names.isEmpty) _botsFolder,
      ...open.folders.keys
          .where((n) => names.isNotEmpty || n != _botsFolder)
          .toList()
        ..sort(),
    ];
    final start = after == null ? 0 : all.indexOf(after.value) + 1;
    return FoldersRead(
      folders: [
        for (final name in all.skip(start).take(foldersPage))
          _entry([...names, name]),
      ],
      more: all.length > start + foldersPage,
    );
  }

  /// The folder of a bot is gone from its place: moved, or deleted.
  void loseFolder(BotId id) {
    final names = _bots[id]!.value.split('/');
    _at(names.sublist(0, names.length - 1))!.folders.remove(names.last);
  }

  /// It is there again, at the same place.
  void returnFolder(BotId id) => _make(_bots[id]!.value);

  /// Where a bot would be put, or why not.
  Placed place(FolderChoice choice) {
    Placed no(FolderProblem why, [BotId? botId]) =>
        (path: null, refused: _refused(why, botId));
    switch (choice) {
      case FreshFolder(:final name):
        var free = name.value;
        for (var n = 2; _at([_botsFolder, free]) != null; n++) {
          free = '${name.value}-$n';
        }
        return (path: FolderPath('$_botsFolder/$free'), refused: null);
      case MakeFolder(:final path):
        final names = path.value.split('/');
        if (names.length < 2) return no(FolderProblemKnown.topFolder);
        if (_at(names.sublist(0, names.length - 1)) == null) {
          return no(FolderProblemKnown.missing);
        }
        return _at(names) == null
            ? (path: path, refused: null)
            : no(FolderProblemKnown.exists);
      case UseFolder(:final path):
        final names = path.value.split('/');
        if (_at(names) == null) return no(FolderProblemKnown.missing);
        final FolderEntry(:state, :botId) = _entry(names);
        return switch (state) {
          FolderStateKnown.free => (path: path, refused: null),
          FolderStateKnown.takenByBot => no(
            FolderProblemKnown.takenByBot,
            botId,
          ),
          _ => no(FolderProblemKnown.notAllowed),
        };
      default:
        return no(FolderProblemKnown.cannotWork);
    }
  }

  void settle(BotId id, FolderPath path) {
    _make(path.value);
    _bots[id] = path;
  }

  FolderEntry _entry(List<String> names) {
    final path = names.join('/');
    final it = _at(names);
    final holder = _bots.entries.toList().find((e) => e.value.value == path);
    final holds =
        names.length > 1 &&
        _bots.values.any((at) => at.value.startsWith('$path/'));
    return FolderEntry(
      name: FolderName(names.last),
      git: it?.isGit ?? false,
      botId: holder?.key,
      state: holder != null
          ? FolderStateKnown.takenByBot
          : holds
          ? FolderStateKnown.holdsBot
          : names.length < 2 || (it?.isOpenOnly ?? false)
          ? FolderStateKnown.openOnly
          : FolderStateKnown.free,
    );
  }

  _Folder? _at(List<String> names) {
    _Folder? at = _home;
    for (final name in names) {
      at = at?.folders[name];
    }
    return at;
  }

  void _make(String path) {
    var at = _home;
    for (final name in path.split('/')) {
      at = at.folders[name] ??= _Folder();
    }
  }
}

CommandRejected _refused(FolderProblem problem, [BotId? botId]) =>
    CommandRejected(
      reason: CommandRejectionKnown.folderRefused,
      folderProblem: problem,
      botId: botId,
    );
