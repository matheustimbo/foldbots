import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/display.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/peek.dart';
import '../../ui/rows.dart';
import '../../words/words.dart';
import '../bot_folder/folder_trail.dart';
import 'controls.dart';

/// From this many letters on the field says how many there are.
const nameNear = 30;
const jobNear = 16;

/// Keeps the lists of [paths] read while it is on screen. They are read again as it opens: no event tells of a new
/// folder.
class ReadsFolders extends StatefulWidget {
  const ReadsFolders({required this.paths, required this.child, super.key});
  final List<FolderPath> paths;
  final Widget child;

  @override
  State<ReadsFolders> createState() => _ReadsFoldersState();
}

class _ReadsFoldersState extends State<ReadsFolders> {
  late final Shown _shown = ClientScope.of(context);
  Map<FolderPath, Cancel> _held = const {};

  @override
  void initState() {
    super.initState();
    onceHere(
      () => _after(() {
        _shown.client.forgetFolders();
        _hold();
      }),
    );
  }

  @override
  void didUpdateWidget(ReadsFolders old) {
    super.didUpdateWidget(old);
    onceHere(() => _after(_hold));
  }

  /// Asking is telling whoever listens, which a build may not do.
  void _after(VoidCallback act) => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) act();
  });

  void _hold() {
    final was = _held;
    _held = {for (final path in widget.paths.toSet()) path: was[path] ?? _shown.client.showFolder(path)};
    for (final MapEntry(key: path, value: release) in was.entries) {
      if (!_held.containsKey(path)) release();
    }
  }

  @override
  void dispose() {
    for (final release in _held.values) {
      release();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// The folder a bot gets, as far as this client can tell. The computer has the last word, and the answer says it.
FolderPath freshFolder(ClientState state, String job) {
  final there = state.folders[botsFolder]?.folders ?? const <FolderEntry>[];
  return inside(botsFolder, expectedFolderName(job, there.map((folder) => folder.name.value))) ?? botsFolder;
}

/// The row of the folder that was chosen, and the way to choose another. Without [onChoose] there is none.
class FolderRow extends StatelessWidget {
  const FolderRow({
    required this.says,
    required this.label,
    required this.onChoose,
    this.wrong,
    this.focusNode,
    this.under,
    super.key,
  });
  final Widget says;
  final String label;
  final VoidCallback? onChoose;
  final String? wrong;
  final FocusNode? focusNode;

  /// What there is to say or do about that folder.
  final Widget? under;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SheetRow(
        onPress: onChoose,
        label: label,
        focusNode: focusNode,
        face: const RowPic(Pic.folder),
        end: onChoose == null
            ? null
            : Padding(
                padding: const EdgeInsets.only(left: 10),
                child: PicIcon(Pic.chevronRight, size: 17, color: context.talk.support),
              ),
        child: RowWords(name: t.newBot.folder.label, says: says),
      ),
      if (wrong != null || under != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(SheetRow.side, 0, SheetRow.side, 13),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 8,
            children: [if (wrong case final wrong?) Trouble(wrong), ?under],
          ),
        ),
    ],
  );
}

/// What it means to work where the owner's own files are.
class Touches extends StatelessWidget {
  const Touches(this.pick, {super.key});
  final FolderPick? pick;

  @override
  Widget build(BuildContext context) {
    final words = t.newBot.folder;
    return switch (pick) {
      PlacePick(isNew: false, :final git) => Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: DefaultTextStyle.merge(
          style: TextStyle(color: context.talk.support),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 7,
            children: [
              Hint(words.noWayBack, first: words.touches),
              if (git) Hint(words.git),
            ],
          ),
        ),
      ),
      _ => const SizedBox.shrink(),
    };
  }
}

/// What the button that chooses a folder shows of [pick]. [fresh]: the folder made with the bot, once it has a name.
Widget pickedFolder(FolderPick? pick, {FolderPath? fresh}) => switch (pick) {
  null => Text(t.newBot.folder.choose),
  FreshPick() => fresh == null ? Text(t.newBot.folder.notNamed) : FolderTrail(fresh),
  PlacePick(:final path) => FolderTrail(path),
};

String pickedAloud(FolderPick? pick, {FolderPath? fresh}) => switch (pick) {
  null => t.newBot.folder.choose,
  FreshPick() => fresh == null ? t.newBot.folder.notNamed : spokenPath(fresh),
  PlacePick(:final path) => spokenPath(path),
};
