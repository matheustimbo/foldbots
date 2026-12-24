import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/display.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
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

/// One line of the owner's to write in.
///
/// STAND-IN for a control of `ui/`, which has no field: the one of a conversation is of many lines.
class WriteLine extends StatefulWidget {
  const WriteLine({
    required this.label,
    required this.value,
    required this.onChanged,
    required this.onEnter,
    this.placeholder,
    this.max,
    this.isWrong = false,
    this.isFixed = false,
    this.isPath = false,
    this.isLast = false,
    this.autofocus = false,
    this.height = Sizes.field,
    this.ground,
    this.focusNode,
    super.key,
  });

  /// What a screen reader says of it.
  final String label;
  final String value;
  final ValueChanged<String> onChanged;
  final VoidCallback onEnter;
  final String? placeholder;

  /// The most letters there is room for.
  final int? max;
  final bool isWrong;

  /// It is on its way as it stands.
  final bool isFixed;

  /// The name of a folder, or the way to one: nothing corrects it.
  final bool isPath;

  /// No field comes after it.
  final bool isLast;
  final bool autofocus;
  final double height;
  final Color? ground;
  final FocusNode? focusNode;

  @override
  State<WriteLine> createState() => _WriteLineState();
}

class _WriteLineState extends State<WriteLine> implements TextSelectionGestureDetectorBuilderDelegate {
  late final _text = TextEditingController(text: widget.value);
  FocusNode? _own;
  FocusNode get _node => widget.focusNode ?? (_own ??= FocusNode(debugLabel: widget.label));
  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);

  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  @override
  void didUpdateWidget(WriteLine old) {
    super.didUpdateWidget(old);
    // Taken from an idea, or gone back to what it was: what is being written is there already.
    if (widget.value == _text.text) return;
    _text.value = TextEditingValue(
      text: widget.value,
      selection: TextSelection.collapsed(offset: widget.value.length),
    );
  }

  @override
  void dispose() {
    _text.dispose();
    _own?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final style = TextStyles.body.copyWith(color: color.text);
    final support = context.talk.support;
    return ListenableBuilder(
      listenable: _node,
      builder: (context, child) =>
          FieldBox(ground: widget.ground, isFocused: _node.hasFocus, isWrong: widget.isWrong, child: child!),
      child: MouseRegion(
        cursor: SystemMouseCursors.text,
        child: _gestures.buildGestureDetector(
          behavior: HitTestBehavior.translucent,
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: widget.height),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
              child: Stack(
                alignment: AlignmentDirectional.centerStart,
                children: [
                  if (widget.placeholder case final placeholder?)
                    ListenableBuilder(
                      listenable: _text,
                      builder: (context, _) => _text.text.isEmpty
                          ? ExcludeSemantics(
                              child: Text(placeholder, style: TextStyles.body.copyWith(color: support), maxLines: 1),
                            )
                          : const SizedBox.shrink(),
                    ),
                  Semantics(
                    label: widget.label,
                    hint: widget.placeholder,
                    validationResult: widget.isWrong
                        ? SemanticsValidationResult.invalid
                        : SemanticsValidationResult.none,
                    child: EditableText(
                      key: editableTextKey,
                      controller: _text,
                      focusNode: _node,
                      autofocus: widget.autofocus,
                      readOnly: widget.isFixed,
                      style: style,
                      cursorColor: color.text,
                      backgroundCursorColor: support,
                      selectionColor: color.focus.withValues(alpha: 0.35),
                      // The gestures are of the whole box, and not only of the letters in it.
                      rendererIgnoresPointer: true,
                      autocorrect: !widget.isPath,
                      enableSuggestions: !widget.isPath,
                      keyboardType: TextInputType.text,
                      textCapitalization: widget.isPath ? TextCapitalization.none : TextCapitalization.sentences,
                      textInputAction: widget.isLast ? TextInputAction.done : TextInputAction.next,
                      inputFormatters: [if (widget.max case final max?) _NoMoreThan(max)],
                      contextMenuBuilder: _menu,
                      onChanged: widget.onChanged,
                      // The focus goes where the page says.
                      onEditingComplete: _text.clearComposing,
                      onSubmitted: (_) => widget.onEnter(),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// Where the system has a menu of its own. The app has no words for one yet.
  static Widget _menu(BuildContext context, EditableTextState field) => SystemContextMenu.isSupportedByField(field)
      ? SystemContextMenu.editableText(editableTextState: field)
      : const SizedBox.shrink();
}

/// Letters as the contract counts them, so that no letter is cut in two.
class _NoMoreThan extends TextInputFormatter {
  const _NoMoreThan(this.max);
  final int max;

  @override
  TextEditingValue formatEditUpdate(TextEditingValue old, TextEditingValue now) {
    if (codePoints(now.text) <= max) return now;
    final text = String.fromCharCodes(now.text.runes.take(max));
    return TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: now.selection.extentOffset.clamp(0, text.length)),
    );
  }
}

/// A line to write in with its name, with how much of it there is room for, and with what is wrong with it.
class Line extends StatelessWidget {
  const Line({
    required this.label,
    required this.value,
    required this.max,
    required this.near,
    required this.wrong,
    required this.isFixed,
    required this.onChanged,
    required this.onEnter,
    required this.focusNode,
    this.isAsked = false,
    this.placeholder,
    this.hint = '',
    this.isLast = false,
    super.key,
  });
  final String label;
  final String value;
  final int max;

  /// From this many letters on, how many there are is said.
  final int near;
  final String? wrong;
  final bool isFixed;
  final ValueChanged<String> onChanged;
  final VoidCallback onEnter;
  final FocusNode focusNode;

  /// It answers the question over it, which is its name too: what is said of it is under it.
  final bool isAsked;
  final String? placeholder;
  final String hint;
  final bool isLast;

  @override
  Widget build(BuildContext context) {
    final support = context.talk.support;
    final written = codePoints(value);
    final small = TextStyles.situation.copyWith(color: support);
    final count = Text(written >= near ? t.newBot.counted(written, max) : '', style: small);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (!isAsked)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.baseline,
              textBaseline: TextBaseline.alphabetic,
              spacing: 12,
              children: [
                // The field says it.
                Expanded(
                  child: ExcludeSemantics(child: Text(label, style: TextStyles.hintStrong)),
                ),
                count,
              ],
            ),
          ),
        WriteLine(
          label: label,
          value: value,
          max: max,
          placeholder: placeholder,
          isWrong: wrong != null,
          isFixed: isFixed,
          isLast: isLast,
          ground: isAsked ? context.talk.background : null,
          focusNode: focusNode,
          onChanged: onChanged,
          onEnter: onEnter,
        ),
        if (wrong case final wrong?) Padding(padding: const EdgeInsets.only(top: 7), child: Trouble(wrong)),
        if (isAsked)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 20),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 12,
                children: [
                  Expanded(child: Text(hint, style: small)),
                  count,
                ],
              ),
            ),
          ),
      ],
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
    _after(() {
      _shown.client.forgetFolders();
      _hold();
    });
  }

  @override
  void didUpdateWidget(ReadsFolders old) {
    super.didUpdateWidget(old);
    _after(_hold);
  }

  /// Asking is telling whoever listens, which a build may not do.
  void _after(VoidCallback act) => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) act();
  });

  void _hold() {
    final was = _held;
    _held = {for (final path in widget.paths) path: was[path] ?? _shown.client.showFolder(path)};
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
