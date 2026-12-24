import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show TextInputAction;
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/line_field.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/plate.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../ui/toast.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';
import '../edit_bot/bot_pages.dart';
import '../new_bot/bot_fields.dart';
import '../new_bot/controls.dart';
import '../new_bot/making_words.dart';
import 'folder_trail.dart';

/// The folder of a bot, written, or found by going through the owner's: `BotFolder.tsx`. The computer says what serves,
/// and what it did not say yet is not offered.
class BotFolderScreen extends StatelessWidget {
  const BotFolderScreen({this.editing, super.key});

  /// The bot it is the folder of. Null: the one being made.
  final EditBotRoute? editing;

  @override
  Widget build(BuildContext context) {
    final botId = editing?.botId;
    return KeyedSubtree(
      key: const ValueKey('the folder of a bot'),
      child: Select(
        (state) => botId == null ? state.draft != null : state.edit?.botId == botId,
        builder: (context, isOpen, _) => isOpen
            ? _Folder(key: ValueKey(botId), moves: botId)
            : PageFrame(
                title: t.folders.title,
                back: t.newBot.back,
                onBack: RouterScope.of(context).up,
                child: const SizedBox.shrink(),
              ),
      ),
    );
  }
}

typedef _Shows = ({Map<FolderPath, FolderList> folders, Map<BotId, String> names, bool existing});

class _Folder extends StatefulWidget {
  const _Folder({required this.moves, super.key});

  /// The bot that leaves its folder for another.
  final BotId? moves;

  @override
  State<_Folder> createState() => _FolderState();
}

class _FolderState extends State<_Folder> {
  /// How long the owner stops writing before the path is looked for.
  static const _readAfter = Duration(milliseconds: 450);

  final _ground = FocusNode(debugLabel: 'the folders', skipTraversal: true);
  Timer? _reading;
  late String _text;
  late Written _written;

  /// The folders that the owner named here. They are made with the bot.
  final _named = <FolderPath>{};
  bool _naming = false;

  /// What of it nothing else keeps.
  late final Typed _typed;
  static const _pathField = 'folder path';
  static const _namedField = 'folders named';
  FolderPath? _chosen;

  @override
  void initState() {
    super.initState();
    _typed = Typed.of(context);
    final state = ClientScope.of(context).state;
    final pick = widget.moves == null ? state.draft!.folder : state.edit!.changes.folder;
    final from = state.settings[widget.moves]?.settings?.folder ?? homeFolder;
    final chosen = pick is PlacePick ? pick.path : null;
    _chosen = chosen;
    _text = (chosen ?? homeFolder).value;
    // A bot that moves starts from beside where it is.
    _written = WrittenPath(chosen ?? above(from));
    if (pick is PlacePick && pick.isNew) _named.add(pick.path);
  }

  @override
  void dispose() {
    _reading?.cancel();
    _typed.texts
      ..remove(_pathField)
      ..remove(_namedField);
    _ground.dispose();
    super.dispose();
  }

  void _write(String text) {
    _typed.texts[_pathField] = text;
    setState(() => _text = text);
    _reading?.cancel();
    _reading = Timer(_readAfter, _read);
  }

  void _read() {
    _reading?.cancel();
    setState(() {
      _written = readWritten(_text);
      _naming = false;
    });
  }

  void _go(FolderPath path) {
    _typed.texts.remove(_pathField);
    _reading?.cancel();
    setState(() {
      _text = path.value;
      _written = WrittenPath(path);
      _naming = false;
    });
    // The row that was pressed is gone.
    _ground.requestFocus();
  }

  void _make(FolderPath path) {
    _named.add(path);
    _typed.texts[_namedField] = [
      for (final each in _named)
        if (each != _chosen) each.value,
    ].join('\n');
    _go(path);
  }

  void _name(Place place, String name) {
    final there = [
      for (final entry in place.list?.folders ?? const <FolderEntry>[]) entry.name.value,
      for (final path in _named)
        if (above(path) == place.open) lastName(path),
    ];
    final (:path, :wrong) = nameFolder(place.open, name, there);
    if (path != null) return _make(path);
    final words = t.folders.named;
    Toaster.of(context).say(switch (wrong!) {
      NameWrong.empty => words.empty,
      NameWrong.hidden => words.hidden,
      NameWrong.exists => words.exists,
      NameWrong.impossible => words.impossible,
    });
  }

  void _use(Place place) {
    final client = ClientScope.of(context).client;
    final isNew = place.state == PlaceHere.isNew;
    final pick = PlacePick(place.open, isNew: isNew, git: !isNew && place.git);
    if (widget.moves == null) {
      client.changeDraft((draft, _) => draft.copyWith(folder: (pick,)));
    } else {
      client.changeEdit((_, _) => BotChanges(folder: pick));
      BotPages.of(context).fold.value = EditFold.folder;
    }
    RouterScope.of(context).up();
  }

  static bool _same(_Shows a, _Shows b) =>
      identical(a.folders, b.folders) && a.existing == b.existing && mapEquals(a.names, b.names);

  @override
  Widget build(BuildContext context) => Select(
    (state) => (
      folders: state.folders,
      names: {for (final bot in state.bots) bot.botId: bot.name},
      existing: offers(state, AbilityKnown.existingFolders),
    ),
    same: _same,
    builder: (context, shows, _) {
      final place = placeOf(shows.folders, _written, _named);
      return ReadsFolders(paths: place.reads, child: _page(context, shows, place));
    },
  );

  Widget _page(BuildContext context, _Shows shows, Place place) {
    final words = t.folders;
    final side = context.shellWidth.placesAside;
    final usable =
        place.trouble == null &&
        switch (place.state) {
          PlaceHere.isNew => true,
          PlaceKnown(state: FolderStateKnown.free) => shows.existing,
          _ => false,
        };
    final button = usable
        ? MainButton(words.use(named(lastName(place.open))), inHeader: side, onPress: () => _use(place))
        : null;
    return PageFrame(
      title: words.title,
      under: words.where,
      back: t.newBot.back,
      onBack: RouterScope.of(context).up,
      scrollFocus: _ground,
      aside: side && !place.noContact ? button : null,
      foot: side || place.noContact
          ? null
          : button ??
                Text(
                  _then(place),
                  style: TextStyles.hint.copyWith(color: context.talk.support),
                  textAlign: TextAlign.center,
                ),
      child: place.noContact ? _noContact() : _folders(context, shows, place),
    );
  }

  Widget _noContact() {
    final words = t.folders.noContact;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16),
      child: PaperCard(
        icon: Pic.network,
        head: words.head,
        says: words.says,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Text(words.what, style: TextStyles.body),
          ),
          Padding(
            padding: const EdgeInsets.only(top: 16),
            child: MainButton(words.again, onPress: () => ClientScope.of(context).client.forgetFolders()),
          ),
        ],
      ),
    );
  }

  Widget _folders(BuildContext context, _Shows shows, Place place) {
    final words = t.folders;
    final Place(:open, :trouble, :list, :state) = place;
    final atHome = open == homeFolder;
    final deep = namesIn(open).length;
    final small = TextStyles.hint.copyWith(color: context.talk.support);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              LineField(
                label: words.write,
                placeholder: words.example,
                value: _text,
                wrong: trouble == null ? null : _troubleText(trouble, shows.names),
                capitals: false,
                corrects: false,
                action: TextInputAction.done,
                onChanged: _write,
                onEnter: () {
                  _read();
                  _ground.requestFocus();
                },
              ),
              if (trouble case FolderMissing(:final name, :final make?))
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: SmallButtons(
                    children: [SmallButton(words.makeWritten(named(name)), onPress: () => _make(make))],
                  ),
                ),
            ],
          ),
        ),
        Padding(
          padding: EdgeInsets.fromLTRB(atHome ? 16 : 6, 16, 10, 6),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: Sizes.touch),
            child: Row(
              spacing: 4,
              children: [
                if (!atHome)
                  IconButtonOf(
                    Pic.arrowLeft,
                    label: words.up(deep > 1 ? displayName(lastName(above(open))) : null),
                    size: 21,
                    onPress: () => _go(above(open)),
                  ),
                Expanded(
                  child: DefaultTextStyle.merge(
                    style: TextStyles.strong,
                    child: atHome ? Text(words.home) : FolderTrail(open),
                  ),
                ),
              ],
            ),
          ),
        ),
        if (deep > 1 && trouble == null)
          if (state case PlaceKnown(state: (FolderStateKnown.holdsBot || FolderStateKnown.openOnly) && final known))
            Padding(
              padding: const EdgeInsets.fromLTRB(22, 0, 22, 10),
              child: Text(known == FolderStateKnown.holdsBot ? words.inHoldsBot : words.inOpenOnly, style: small),
            ),
        if (list == null)
          Semantics(
            container: true,
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 16),
              child: Row(
                spacing: 12,
                children: [
                  const Dots(),
                  Expanded(child: Text(words.reading, style: small)),
                ],
              ),
            ),
          )
        else
          SheetRows(
            children: [
              for (final entry in list.folders)
                _FolderRow(
                  key: ValueKey(entry.name),
                  entry: entry,
                  first: atHome,
                  bot: shows.names[entry.botId],
                  own: widget.moves != null && entry.botId == widget.moves,
                  onOpen: () => _go(inside(open, entry.name.value) ?? open),
                ),
              if (list.folders.isEmpty && !atHome)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 16),
                  child: Text(
                    state != PlaceHere.isNew
                        ? words.noneInside
                        : widget.moves == null
                        ? words.isNew
                        : t.editBot.folder.isNew,
                    style: TextStyles.hint.copyWith(color: context.fold.color.hint),
                  ),
                ),
              if (!atHome && state != PlaceHere.isNew)
                _naming
                    ? _NameFolder(onName: (name) => _name(place, name))
                    : PlateRow(
                        icon: Pic.plus,
                        name: words.make,
                        arrow: false,
                        onPress: () => setState(() => _naming = true),
                      ),
            ],
          ),
        if (atHome && list != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(22, 6, 22, 16),
            child: Text(words.notShown, style: TextStyles.hint.copyWith(color: context.fold.color.hint)),
          ),
      ],
    );
  }

  static String _troubleText(FolderTrouble trouble, Map<BotId, String> names) {
    final words = t.folders;
    return switch (trouble) {
      FolderMissing() => words.wrong(FolderProblemKnown.missing),
      FolderOfBot(:final botId) => folderText(FolderProblemKnown.takenByBot, names[botId]),
      FolderClosed.notAllowed => words.wrong(FolderProblemKnown.notAllowed),
      FolderClosed.othersCanWrite => words.wrong(FolderProblemKnown.othersCanWrite),
      FolderClosed.cannotWork => words.wrong(FolderProblemKnown.cannotWork),
      FolderRefused(:final reason) => whyNot(reason),
    };
  }

  /// What to do next, while the open folder cannot be used.
  static String _then(Place place) {
    final then = t.folders.then;
    return switch (place.trouble) {
      FolderOfBot() => then.another,
      FolderMissing(make: _?) => then.makeOrOpen,
      _? => then.above,
      null => switch (namesIn(place.open).length) {
        0 => then.start,
        1 => then.open,
        _ => then.another,
      },
    };
  }
}

class _FolderRow extends StatelessWidget {
  const _FolderRow({
    required this.entry,
    required this.first,
    required this.bot,
    required this.own,
    required this.onOpen,
    super.key,
  });
  final FolderEntry entry;

  /// It is right in the owner's home, where no folder serves.
  final bool first;

  /// Who works in it, when this client knows them.
  final String? bot;

  /// The bot that moves works in it.
  final bool own;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final words = t.folders;
    final state = entry.state;
    final taken = state == FolderStateKnown.takenByBot;
    // A state that this version does not know opens nothing.
    final closed = taken || state is! FolderStateKnown;
    final bot = this.bot;
    final note = switch (state) {
      _ when own => t.editBot.folder.now,
      FolderStateKnown.takenByBot => bot == null ? words.aBotWorksHere : words.worksHere(isolate(bot)),
      _ when first => null,
      FolderStateKnown.holdsBot => words.holdsBot,
      FolderStateKnown.openOnly => words.openOnly,
      _ => null,
    };
    void tell() {
      final says = own
          ? t.editBot.folder.now
          : taken
          ? (bot == null ? words.aBotWorksHereAlready : words.worksHereAlready(isolate(bot)))
          : null;
      if (says != null) Toaster.of(context).say(says);
    }

    return SheetRow(
      dim: closed,
      onPress: closed ? tell : onOpen,
      face: const Padding(padding: EdgeInsets.only(left: 3), child: Plate(Pic.folder)),
      end: Padding(
        padding: const EdgeInsets.only(left: 10),
        child: PicIcon(
          closed ? Pic.lock : Pic.chevronRight,
          size: closed ? 17 : 18,
          stroke: closed ? 2 : 2.2,
          color: context.fold.color.faint,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Said(
            displayName(entry.name.value),
            style: closed
                ? TextStyles.body.copyWith(color: context.talk.support)
                : TextStyles.strong.copyWith(color: context.fold.color.text),
          ),
          if (note != null) Text(note, style: TextStyles.hint.copyWith(color: context.fold.color.hintStrong)),
        ],
      ),
    );
  }
}

/// The name of a folder that is to be made where the owner is.
class _NameFolder extends StatefulWidget {
  const _NameFolder({required this.onName});
  final ValueChanged<String> onName;

  @override
  State<_NameFolder> createState() => _NameFolderState();
}

class _NameFolderState extends State<_NameFolder> {
  /// As many letters as a folder's name takes.
  static const _max = 80;
  final _field = FocusNode(debugLabel: 'the name of a new folder');
  String _name = '';
  late final Typed _typed;
  static const _nameField = 'folder name';

  void _write(String name) {
    _typed.texts[_nameField] = name;
    setState(() => _name = name);
  }

  void _done() => widget.onName(_name);

  /// The owner asked for it: it takes the focus from the page, which `autofocus` does not.
  @override
  void initState() {
    super.initState();
    _typed = Typed.of(context);
    _field.requestFocus();
  }

  @override
  void dispose() {
    _typed.texts.remove(_nameField);
    _field.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(12, 11, 12, 12),
    child: Row(
      spacing: 8,
      children: [
        Expanded(
          child: LineField(
            aloud: t.folders.makeName,
            placeholder: t.folders.makeName,
            value: _name,
            max: _max,
            capitals: false,
            action: TextInputAction.done,
            focusNode: _field,
            height: 48,
            color: context.talk.background,
            onChanged: _write,
            onEnter: _done,
          ),
        ),
        SmallButton(t.folders.makeIt, least: 48, onPress: _done),
      ],
    ),
  );
}
