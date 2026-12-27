import 'package:flutter/services.dart' show TextInputAction;
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState;

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/fold.dart';
import '../../ui/icon.dart';
import '../../ui/line_field.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/peek.dart';
import '../../ui/rows.dart';
import '../../ui/toast.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';
import '../bot_face/face_parts.dart';
import '../bot_folder/folder_trail.dart';
import '../new_bot/bot_fields.dart';
import '../new_bot/controls.dart';
import '../new_bot/make_frame.dart';
import '../new_bot/making_words.dart';
import '../new_bot/quick_bot.dart' show FaceButtons, sameWords;
import '../new_bot/work.dart';
import 'bot_pages.dart';
import 'removal.dart';

/// Edits, pauses and removes a bot: `EditBot.tsx`. All is in sight, as on the page that makes one. What a bot at work
/// cannot take now has a lock, and the way to pause it.
class EditBotScreen extends StatelessWidget {
  const EditBotScreen(this.route, {super.key});
  final EditBotRoute route;

  @override
  Widget build(BuildContext context) => KeyedSubtree(
    key: ValueKey(('editing', route.botId)),
    child: Select(
      (state) => state.edit?.botId == route.botId,
      builder: (context, isOpen, _) => isOpen
          ? _Editing(route)
          // It opens in a moment, or it was saved and gives way.
          : PageFrame(
              title: '',
              back: t.newBot.back,
              onBack: RouterScope.of(context).up,
              child: const SizedBox.shrink(),
            ),
    ),
  );
}

typedef _Shows = ({
  BotEdit edit,
  Bot bot,
  SettingsRead? read,
  Saving? saving,
  Pausing? pausing,
  Map<BotField, String> wrong,
  String? question,
  bool edits,
  bool moves,
  bool pauses,
  bool removes,
  WorkOffers can,
  bool noticed,
});

class _Editing extends StatefulWidget {
  const _Editing(this.route);
  final EditBotRoute route;

  @override
  State<_Editing> createState() => _EditingState();
}

class _EditingState extends State<_Editing> {
  late final _client = ClientScope.of(context).client;
  late final _open = BotPages.of(context).fold;
  final _name = FocusNode(debugLabel: 'name');
  final _job = FocusNode(debugLabel: 'job');
  final _face = FocusNode(debugLabel: 'change the face');
  final _folder = FocusNode(debugLabel: 'folder');
  final _ground = FocusNode(debugLabel: 'the page', skipTraversal: true);
  final _rows = {for (final fold in EditFold.values) fold: GlobalKey()};
  final _typing = Typing();

  /// The question about another folder, which the button that saves asks.
  final _saves = Asking.standing();
  final _drops = Asking.standing();
  int _drawn = 0;

  /// What the owner tried to save the bot without.
  Set<BotField> _tried = const {};

  /// The field that the last refusal was about.
  BotField? _refused;

  /// The page of the face or of the folder, when the owner comes back from there.
  EditPart? _from;

  @override
  void initState() {
    super.initState();
    for (final each in [_open, _saves, _drops]) {
      each.addListener(_changed);
    }
    onceHere(
      () => setState(() {
        _from = switch (BotPages.of(context).last) {
          EditBotRoute(:final part, :final botId) when botId == widget.route.botId && part != EditPart.all => part,
          _ => null,
        };
        if (_from == EditPart.face) _face.requestFocus();
        if (_from == EditPart.folder) _folder.requestFocus();
      }),
    );
    if (_open.value case final fold?) _bringUp(fold);
  }

  void _changed() => setState(() {});

  @override
  void dispose() {
    _open.removeListener(_changed);
    for (final each in [_saves, _drops, _typing, _name, _job, _face, _folder, _ground]) {
      each.dispose();
    }
    super.dispose();
  }

  /// The row that the owner is sent to, or asked about, is in view.
  void _bringUp(EditFold fold) => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) _rows[fold]!.currentContext?.findRenderObject()?.showOnScreen();
  });

  void _show(EditFold? fold) {
    _saves.stop();
    _open.value = fold;
  }

  void _toggle(EditFold fold) => _show(_open.value == fold ? null : fold);

  void _change(BotField? field, BotChanges Function(Edited edited, double Function() random) next) {
    _client.changeEdit(next);
    if (_tried.contains(field)) setState(() => _tried = {..._tried}..remove(field));
  }

  /// What saving asks first, as [state] has it: the bot would forget its conversation. Null: nothing. The button asks
  /// this, and the save looks at it again.
  String? _question(ClientState state) {
    final edit = state.edit;
    final bot = botById(state, widget.route.botId);
    if (edit == null || bot == null) return null;
    final changes = readyIn(bot, changesOf(state, edit));
    return changes.folder == null || wrongInEdit(state, edit).isNotEmpty ? null : _told(bot, changes);
  }

  /// What was typed is not taken back with one press.
  static String? _typed(Bot bot, BotChanges changes) =>
      changes.name == null && changes.job == null ? null : _told(bot, changes);

  /// [answered]: the question that this press is the owner's yes to.
  void _save(String? answered) {
    final state = ClientScope.of(context).state;
    final edit = state.edit;
    final bot = botById(state, widget.route.botId);
    if (edit == null || bot == null) return;
    // Something came after the page was last drawn, and the button did not ask about this. It does once it is drawn.
    if (_question(state) case final now? when now != answered) return _show(EditFold.folder);
    final wrongs = wrongInEdit(state, edit);
    if (wrongs.firstOrNull case final first?) {
      setState(() => _tried = {for (final wrong in wrongs) wrong.field});
      return (first.field == BotField.job ? _job : _name).requestFocus();
    }
    if (_client.saveEdit()) return;
    // All that changed waits: the page shows why.
    _open.value = switch (waitsIn(bot, changesOf(state, edit))) {
      BotPart.folder => EditFold.folder,
      BotPart.strength => EditFold.strength,
      BotPart.acts => EditFold.acts,
      _ => null,
    };
  }

  void _drop(String? answered) {
    final state = ClientScope.of(context).state;
    final edit = state.edit;
    final bot = botById(state, widget.route.botId);
    if (edit == null || bot == null) return;
    if (_typed(bot, changesOf(state, edit)) case final now? when now != answered) return;
    _client.dropEdit();
    setState(() => _tried = const {});
    Toaster.of(context).say(t.editBot.discarded);
    _ground.requestFocus();
  }

  Stopped? _failed(ClientState state, Saving? saving) => switch (saving?.status) {
    final Failed failed => failedEditText(state, saving!.command, failed),
    _ => null,
  };

  _Shows? _shows(ClientState state) {
    final edit = state.edit;
    final bot = botById(state, widget.route.botId);
    if (edit == null || bot == null) return null;
    final saving = state.savings[bot.botId];
    final notice = bot.folderNotice;
    return (
      edit: edit,
      bot: bot,
      read: state.settings[bot.botId],
      saving: saving,
      pausing: state.pauses[bot.botId],
      wrong: {
        if (_tried.isNotEmpty)
          for (final wrong in wrongInEdit(state, edit))
            if (_tried.contains(wrong.field)) wrong.field: wrongText(wrong, MakePage.quick),
        if (_failed(state, saving) case (:final field?, :final says, what: _)) field: says,
      },
      question: _question(state),
      edits: mayEdit(state, bot),
      moves: mayMove(state, bot),
      pauses: mayPause(state),
      removes: mayRemove(state, bot),
      can: workOffers(state),
      noticed: notice != null && notice.clientId == state.clientId && (state.devices?.length ?? 0) > 1,
    );
  }

  static bool _same(_Shows? a, _Shows? b) {
    if (a == null || b == null) return a == b;
    return a.edit == b.edit &&
        a.bot == b.bot &&
        a.read == b.read &&
        a.saving == b.saving &&
        a.pausing == b.pausing &&
        sameWords(a.wrong, b.wrong) &&
        a.question == b.question &&
        (a.edits, a.moves, a.pauses, a.removes, a.can, a.noticed) ==
            (b.edits, b.moves, b.pauses, b.removes, b.can, b.noticed);
  }

  @override
  Widget build(BuildContext context) => Select(
    _shows,
    same: _same,
    builder: (context, shows, _) => shows == null ? const SizedBox.shrink() : _page(context, shows),
  );

  /// The field that the service refused takes the focus, and the folder's row opens.
  void _follow(BotField? refused) {
    if (refused == _refused) return;
    _refused = refused;
    if (refused == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (refused == BotField.name) _name.requestFocus();
      if (refused == BotField.folder) _open.value = EditFold.folder;
    });
  }

  Widget _page(BuildContext context, _Shows shows) {
    final state = ClientScope.of(context).state;
    final _Shows(:edit, :bot, :saving, :edits, :moves) = shows;
    final edited = editedOf(state, edit)!;
    final changes = changesOf(state, edit);
    final status = saving?.status;
    final busy = isInAir(status);
    final failed = _failed(state, saving);
    _follow(failed?.field);
    final words = t.editBot;
    final working = isAtWork(bot);
    final side = context.shellWidth.placesAside;
    final router = RouterScope.of(context);
    void go(EditPart part) => router.go(widget.route.at(part), beside: context.shellWidth.beside);
    final buttons = _buttons(shows, changes, failed, side: side);
    final notices = [
      if (failed != null && failed.field == null) NotMade(children: [Trouble(failed.says), Hint(failed.what)]),
      if (status is Unsure)
        Semantics(container: true, liveRegion: true, child: NotMade(children: [Hint(words.notKnownYet)])),
      if (working && (edits || moves))
        NotMade(children: [Hint(words.whatWaits, first: words.isWorking(isolate(bot.name)))]),
    ];
    return MakeFrame(
      title: words.title(isolate(calledBy(bot))),
      under: situationText(bot),
      back: t.newBot.back,
      onBack: router.up,
      focused: _from == null,
      ground: _ground,
      aside: side ? buttons : null,
      foot: side ? null : buttons,
      first: notices.isEmpty ? null : Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: notices),
      bot: (context, stage, {required two}) => BotOnTop(
        look: edited.look,
        stage: stage,
        drawn: _drawn,
        state: busy
            ? FoldieState.thinking
            : bot.paused ?? false
            ? FoldieState.paused
            : FoldieState.idle,
        typing: _typing,
        space: two ? const EdgeInsets.only(top: 26) : const EdgeInsets.fromLTRB(16, 2, 16, 14),
        name: BotCalled(name: edited.name, job: edited.job, holdsName: true, holdsJob: edits),
        under: edits
            ? FaceButtons(
                face: _face,
                isOff: busy,
                onFace: () => go(EditPart.face),
                onDraw: () {
                  _change(null, (edited, random) => BotChanges(look: drawnLook(edited.look, random)));
                  setState(() => _drawn++);
                },
              )
            : null,
      ),
      fields: (context, {required two}) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (edits) _texts(edited, shows.wrong, busy: busy, two: two),
          if (edits || moves)
            _Part(words.works, first: !edits, child: _works(shows, edited, changes, failed, () => go(EditPart.folder))),
          if (shows.pauses || shows.removes)
            _Part(
              words.thisBot,
              first: !edits && !moves,
              child: _thisBot(shows, working: working),
            ),
        ],
      ),
    );
  }

  /// Null while nothing changed.
  Widget? _buttons(_Shows shows, BotChanges changes, Stopped? failed, {required bool side}) {
    final _Shows(:bot, :saving, :question) = shows;
    final words = t.editBot;
    final busy = isInAir(saving?.status);
    // What the bot would forget is said before, in the row of the folder, and the button asks.
    _saves.about(busy ? null : question);
    final asks = _saves.isAsking;
    final typed = _typed(bot, changes);
    _drops.about(
      asks || busy ? null : typed,
      // It is "Cancelar" while the other one asks.
      first: asks ? null : 'discard',
    );
    if (changes.isEmpty) return null;
    final asksToDrop = _drops.isAsking;
    final save = AskOrBusy(
      busy: busy ? words.saving : null,
      child: AskPress(
        asking: _saves,
        onAsk: () {
          _open.value = EditFold.folder;
          _bringUp(EditFold.folder);
        },
        onConfirm: busy ? () {} : () => _save(asks ? question : null),
        radius: MainFace.radius,
        child: MainFace(
          busy
              ? words.saving
              : asks
              ? words.folder.confirm
              : failed != null && failed.field == null
              ? t.newBot.again
              : words.save,
          look: busy
              ? MainLook.faint
              : asks
              ? MainLook.asks
              : MainLook.strong,
          before: busy ? Dots(color: context.talk.answerText) : null,
          inHeader: side,
        ),
      ),
    );
    final drop = busy
        ? null
        : asks
        ? QuietButton(t.devices.cancel, inHeader: side, onPress: _saves.cancel)
        : AskPress(
            asking: _drops,
            onConfirm: () => _drop(asksToDrop ? typed : null),
            child: QuietFace(asksToDrop ? words.confirmDiscard : words.discard, inHeader: side),
          );
    final aloud = Aloud(
      asks || asksToDrop
          ? t.devices.again
          : _saves.wasWithdrawn || _drops.wasWithdrawn
          ? t.confirm.withdrawn
          : null,
    );
    return side
        ? Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (drop != null) Flexible(child: drop),
              const SizedBox(width: 12),
              Flexible(child: save),
              aloud,
            ],
          )
        : Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              save,
              if (drop != null) Padding(padding: const EdgeInsets.only(top: 6), child: drop),
              aloud,
            ],
          );
  }

  /// The bot, and all that the changes are, so that a question is of these and no others.
  static String _told(Bot bot, BotChanges changes) => [
    bot.botId.value,
    bot.name,
    changes.look?.toJson(),
    changes.name,
    changes.job,
    changes.folder?.path.value,
    changes.folder?.isNew,
    changes.strength,
    changes.acts,
    changes.publishes,
  ].join('\n');

  Widget _texts(Edited edited, Map<BotField, String> wrong, {required bool busy, required bool two}) => Padding(
    padding: EdgeInsets.fromLTRB(16, two ? 0 : 15, 16, 0),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 15,
      children: [
        LineField(
          label: t.newBot.name.label,
          value: edited.name,
          max: nameMax,
          near: nameNear,
          wrong: wrong[BotField.name],
          fixed: busy,
          focusNode: _name,
          onChanged: (value) {
            _typing.typed();
            _change(BotField.name, (_, _) => BotChanges(name: value));
          },
          onEnter: _job.requestFocus,
        ),
        LineField(
          label: t.newBot.job.label,
          value: edited.job,
          max: jobMax,
          near: jobNear,
          wrong: wrong[BotField.job],
          fixed: busy,
          action: TextInputAction.done,
          focusNode: _job,
          onChanged: (value) {
            _typing.typed();
            _change(BotField.job, (_, _) => BotChanges(job: value));
          },
          onEnter: _job.unfocus,
        ),
      ],
    ),
  );

  Widget _works(_Shows shows, Edited edited, BotChanges changes, Stopped? failed, VoidCallback onFolder) {
    final _Shows(:bot, :read) = shows;
    final work = edited.work;
    if (work == null) {
      final reason = read?.reason;
      if (reason == null) return const SizedBox.shrink();
      return NotMade(
        children: [
          Trouble(whyNot(reason)),
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: SmallButtons(
              children: [SmallButton(t.conversation.retry, onPress: () => _client.readSettings(bot.botId))],
            ),
          ),
        ],
      );
    }
    final working = isAtWork(bot);
    final open = _open.value;
    final folder = edited.folder;
    return SheetRows(
      under: 0,
      children: [
        Fold(
          key: _rows[EditFold.folder],
          icon: Pic.folder,
          name: t.editBot.folder.name,
          says: folder == null ? null : FolderTrail(folder),
          locked: working || !shows.moves,
          open: open == EditFold.folder,
          focusNode: _folder,
          onToggle: () => _toggle(EditFold.folder),
          child: _folderFold(shows, changes, failed, onFolder),
        ),
        if (shows.edits)
          ...workFolds(
            work: work,
            can: shows.can,
            open: open?.part,
            onOpen: (part) => _show(part == null ? null : EditFold.of(part)),
            onChange: (next) => _change(
              null,
              (_, _) => BotChanges(strength: next.strength, acts: next.acts, publishes: next.publishes),
            ),
            lockOn: (part) => switch (part) {
              WorkPart.strength when working => _lock(shows, BotPart.strength, isSet: changes.strength != null),
              WorkPart.acts when working => _lock(shows, BotPart.acts, isSet: changes.acts != null),
              _ => null,
            },
          ),
      ],
    );
  }

  /// Why a part of a bot at work does not change. [isSet]: the owner chose something there before.
  Widget _lock(_Shows shows, BotPart part, {required bool isSet}) {
    final words = t.editBot;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Hint(words.locked(isolate(shows.bot.name))),
        if (isSet) Padding(padding: const EdgeInsets.only(top: 7), child: Hint(words.setAside)),
        if (shows.pauses || isSet)
          FoldActions(
            children: [
              if (shows.pauses)
                FoldButton(words.pauseNow, onPress: () => _client.setPaused(shows.bot.botId, paused: true)),
              if (isSet)
                FoldButton(
                  part == BotPart.folder ? words.folder.keep : words.keepAsIs,
                  quiet: true,
                  onPress: () => _client.keepPart(part),
                ),
            ],
          ),
      ],
    );
  }

  Widget _folderFold(_Shows shows, BotChanges changes, Stopped? failed, VoidCallback onFolder) {
    if (!shows.moves) return Hint(t.refusal(CommandRejectionKnown.unknownCommand));
    if (isAtWork(shows.bot)) return _lock(shows, BotPart.folder, isSet: changes.folder != null);
    final words = t.editBot.folder;
    final name = isolate(shows.bot.name);
    final refused = failed?.field == BotField.folder ? failed!.says : null;
    if (changes.folder case final folder?) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (refused != null) Padding(padding: const EdgeInsets.only(bottom: 7), child: Trouble(refused)),
          Hint(words.noWayBack, first: words.willForget(name)),
          const SizedBox(height: 7),
          Hint(words.stays),
          if (refused == null) Touches(folder, ground: context.fold.color.sheet),
          FoldActions(
            children: [
              FoldButton(words.another, onPress: onFolder),
              FoldButton(words.keep, quiet: true, onPress: () => _client.keepPart(BotPart.folder)),
            ],
          ),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Hint(words.forgets(name)),
        if (shows.noticed) Padding(padding: const EdgeInsets.only(top: 7), child: Hint(words.ownNotice)),
        FoldActions(children: [FoldButton(words.change, onPress: onFolder)]),
      ],
    );
  }

  Widget _thisBot(_Shows shows, {required bool working}) {
    final _Shows(:bot, :pausing) = shows;
    final words = t.editBot;
    final paused = bot.paused ?? false;
    final pause = PlateRow(
      icon: paused ? Pic.play : Pic.pause,
      name: paused ? words.resume.name : words.pause.name,
      says: Text(
        paused
            ? words.resume.says
            : working
            ? words.pause.atWork
            : words.pause.says,
      ),
      arrow: false,
      dim: pausing != null,
      onPress: () => _client.setPaused(bot.botId, paused: !paused),
    );
    return SheetRows(
      under: 0,
      children: [
        if (shows.pauses) pause,
        if (shows.removes)
          Fold(
            key: _rows[EditFold.remove],
            icon: Pic.bin,
            name: words.remove.name,
            says: Text(words.remove.says),
            open: _open.value == EditFold.remove,
            onToggle: () => _toggle(EditFold.remove),
            child: Removal(bot.botId, onAsk: _saves.stop),
          ),
      ],
    );
  }
}

/// A part of the page under its name.
class _Part extends StatelessWidget {
  const _Part(this.name, {required this.child, required this.first});
  final String name;
  final Widget child;

  /// Nothing is over it but the bot.
  final bool first;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(top: first ? 8 : 22),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(22, 0, 22, 9),
          child: Semantics(header: true, child: Text(name, style: TextStyles.group)),
        ),
        child,
      ],
    ),
  );
}
