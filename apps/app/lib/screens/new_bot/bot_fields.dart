import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/display.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/peek.dart';
import '../../ui/plate.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../bot_folder/folder_trail.dart';
import 'controls.dart';

/// From this many letters on the field says how many there are.
const nameNear = 30;
const jobNear = 16;

const _radius = BorderRadius.all(Radius.circular(12));

/// The box of something the owner fills in. [ring]: it has the focus, or something is wrong with it.
class FieldBox extends StatelessWidget {
  const FieldBox({required this.child, this.ground, this.isFocused = false, this.isWrong = false, super.key});
  final Widget child;
  final Color? ground;
  final bool isFocused;
  final bool isWrong;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return DecoratedBox(
      decoration: BoxDecoration(color: ground ?? color.sheet, borderRadius: _radius),
      position: DecorationPosition.background,
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: _radius,
          border: Border.all(
            color: isWrong
                ? color.stoppedTalk
                : isFocused
                ? context.talk.strong
                : color.line,
            width: isWrong || isFocused ? 2 : 1,
          ),
        ),
        child: child,
      ),
    );
  }
}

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

/// The folder that was chosen, and the way to choose another. Without [onChoose] there is none.
class FolderButton extends StatelessWidget {
  const FolderButton({
    required this.child,
    required this.label,
    required this.onChoose,
    this.wrong,
    this.ground,
    this.focusNode,
    super.key,
  });
  final Widget child;
  final String label;
  final VoidCallback? onChoose;
  final String? wrong;
  final Color? ground;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final box = FieldBox(
      ground: ground,
      isWrong: wrong != null,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.field),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(9, 8, 12, 8),
          child: Row(
            spacing: 12,
            children: [
              const Plate(Pic.folder),
              Expanded(child: child),
              if (onChoose != null) PicIcon(Pic.chevronRight, size: 18, stroke: 2.2, color: context.talk.support),
            ],
          ),
        ),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (onChoose case final onChoose?)
          Press(onPress: onChoose, label: label, focusNode: focusNode, radius: _radius, child: box)
        else
          box,
        if (wrong case final wrong?) Padding(padding: const EdgeInsets.only(top: 7), child: Trouble(wrong)),
      ],
    );
  }
}

/// What it means to work where the owner's own files are.
class Touches extends StatelessWidget {
  const Touches(this.pick, {this.ground, this.top = 10, super.key});
  final FolderPick? pick;
  final Color? ground;
  final double top;

  @override
  Widget build(BuildContext context) {
    final words = t.newBot.folder;
    return switch (pick) {
      PlacePick(isNew: false, :final git) => Padding(
        padding: EdgeInsets.only(top: top),
        child: SoftBox(
          color: ground,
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
