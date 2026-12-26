import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart' show TextInputAction;
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState;

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/fold.dart';
import '../../ui/icon.dart';
import '../../ui/line_field.dart';
import '../../ui/page_buttons.dart';
import '../../ui/peek.dart';
import '../../ui/rows.dart';
import '../../words/words.dart';
import '../bot_face/face_parts.dart';
import '../edit_bot/bot_pages.dart';
import 'bot_fields.dart';
import 'controls.dart';
import 'make_frame.dart';
import 'making_words.dart';
import 'work.dart';

/// Whether there is a pointer, and so most likely a keyboard: on a phone, one does not jump up by itself.
bool hasPointer() => RendererBinding.instance.mouseTracker.mouseIsConnected;

typedef _Shows = ({
  BotDraft draft,
  bool isSending,
  Stopped? stopped,
  Map<BotField, String> wrong,
  FolderPath fresh,
  bool existing,
  WorkOffers can,
});

/// A new bot from the second one on: all in sight, and a name and what it does are enough.
class QuickBot extends StatefulWidget {
  const QuickBot({required this.onBack, super.key});
  final VoidCallback onBack;

  @override
  State<QuickBot> createState() => _QuickBotState();
}

class _QuickBotState extends State<QuickBot> {
  late final _client = ClientScope.of(context).client;
  final _name = FocusNode(debugLabel: 'name');
  final _job = FocusNode(debugLabel: 'job');
  final _folder = FocusNode(debugLabel: 'folder');
  final _face = FocusNode(debugLabel: 'change the face');
  final _typing = Typing();
  int _drawn = 0;

  /// What the owner tried to make the bot without.
  Set<BotField> _tried = const {};
  bool _works = false;
  WorkPart? _part;
  FocusNode? _first;

  /// The field that the last refusal was about.
  BotField? _refused;

  @override
  void initState() {
    super.initState();
    onceHere(
      () => setState(() {
        _first = switch (BotPages.of(context).last) {
          FixedRoute.botFace => _face,
          FixedRoute.botFolder => _folder,
          _ => hasPointer() ? _name : null,
        }?..requestFocus();
      }),
    );
  }

  @override
  void dispose() {
    for (final node in [_name, _job, _folder, _face]) {
      node.dispose();
    }
    _typing.dispose();
    super.dispose();
  }

  FocusNode _nodeOf(BotField field) => switch (field) {
    BotField.name => _name,
    BotField.job => _job,
    BotField.folder => _folder,
  };

  void _change(BotField? field, BotDraft Function(BotDraft draft, double Function() random) next) {
    _client.changeDraft(next);
    if (_tried.contains(field)) setState(() => _tried = {..._tried}..remove(field));
  }

  void _make() {
    final state = ClientScope.of(context).state;
    final draft = state.draft;
    if (draft == null) return;
    final wrongs = wrongWith(state, draft);
    if (wrongs.isNotEmpty) {
      setState(() => _tried = {for (final wrong in wrongs) wrong.field});
      return _nodeOf(wrongs.first.field).requestFocus();
    }
    setState(() => _part = null);
    _client.makeBot(role: ideaOf(draft.job)?.does);
  }

  _Shows? _shows(ClientState state) {
    final draft = state.draft;
    if (draft == null) return null;
    final making = state.making;
    final stopped = switch (making?.status) {
      final Failed failed => failedText(state, making!.command, failed, MakePage.quick),
      _ => null,
    };
    return (
      draft: draft,
      isSending: making?.status is Sending,
      stopped: stopped,
      wrong: {
        if (_tried.isNotEmpty)
          for (final wrong in wrongWith(state, draft))
            if (_tried.contains(wrong.field)) wrong.field: wrongText(wrong, MakePage.quick),
        if (stopped case (:final field?, :final says, what: _)) field: says,
      },
      fresh: freshFolder(state, draft.job),
      existing: offers(state, AbilityKnown.existingFolders),
      can: workOffers(state),
    );
  }

  static bool _same(_Shows? a, _Shows? b) {
    if (a == null || b == null) return a == b;
    return a.draft == b.draft &&
        a.isSending == b.isSending &&
        a.stopped == b.stopped &&
        sameWords(a.wrong, b.wrong) &&
        a.fresh == b.fresh &&
        a.existing == b.existing &&
        a.can == b.can;
  }

  @override
  Widget build(BuildContext context) => ReadsFolders(
    paths: const [botsFolder],
    child: Select(
      _shows,
      same: _same,
      builder: (context, shows, _) {
        if (shows == null) return const SizedBox.shrink();
        final refused = shows.stopped?.field;
        if (refused != _refused) {
          _refused = refused;
          if (refused != null) {
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (mounted) _nodeOf(refused).requestFocus();
            });
          }
        }
        return _page(context, shows);
      },
    ),
  );

  Widget _page(BuildContext context, _Shows shows) {
    final (:draft, :isSending, :stopped, wrong: _, fresh: _, existing: _, can: _) = shows;
    final words = t.newBot;
    final side = context.shellWidth.placesAside;
    final empty = emptyFields(draft);
    final missing = empty.isEmpty
        ? null
        : words.missing(
            words.list([
              for (final field in empty)
                switch (field) {
                  BotField.name => words.things.name,
                  BotField.job => words.things.job,
                  BotField.folder => words.things.folder,
                },
            ]),
            empty.length,
          );
    final hint = missing == null
        ? null
        : Text(
            missing,
            style: TextStyles.hint.copyWith(color: context.talk.support),
            textAlign: side ? TextAlign.end : TextAlign.center,
          );
    final button = MainButton(
      isSending
          ? words.making
          : stopped != null && stopped.field == null
          ? words.again
          : words.make,
      busy: isSending,
      faint: missing != null,
      inHeader: side,
      onPress: _make,
    );
    final router = RouterScope.of(context);
    final beside = context.shellWidth.beside;
    return MakeFrame(
      title: words.title,
      under: isSending ? words.making : null,
      back: words.back,
      onBack: widget.onBack,
      focused: _first == null,
      aside: side
          ? Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 12,
              children: [
                if (hint != null) Flexible(child: hint),
                Flexible(flex: 2, child: button),
              ],
            )
          : null,
      foot: side ? null : Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 8, children: [?hint, button]),
      first: stopped != null && stopped.field == null
          ? NotMade(children: [Trouble(stopped.says), Hint(stopped.what)])
          : null,
      bot: (context, stage, {required two}) => BotOnTop(
        look: draft.look,
        stage: stage,
        drawn: _drawn,
        state: isSending ? FoldieState.thinking : FoldieState.idle,
        typing: _typing,
        space: two ? const EdgeInsets.only(top: 26) : const EdgeInsets.fromLTRB(16, 2, 16, 14),
        name: BotCalled(name: draft.name, job: draft.job, holdsName: true, holdsJob: true),
        under: FaceButtons(
          face: _face,
          isOff: isSending,
          onFace: () => router.go(FixedRoute.botFace, beside: beside),
          onDraw: () {
            _change(null, (draft, random) => draft.copyWith(look: drawnLook(draft.look, random)));
            setState(() => _drawn++);
          },
        ),
      ),
      fields: (context, {required two}) => _fields(
        context,
        shows,
        two: two,
        onFolder: () => router.go(FixedRoute.botFolder, beside: beside),
      ),
    );
  }

  Widget _fields(BuildContext context, _Shows shows, {required bool two, required VoidCallback onFolder}) {
    final (:draft, :isSending, stopped: _, :wrong, :fresh, :existing, :can) = shows;
    final words = t.newBot;
    final freshNow = isGiven(draft.job) ? fresh : null;
    final folder = draft.folder;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: EdgeInsets.fromLTRB(16, two ? 0 : 15, 16, 0),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              LineField(
                label: words.name.label,
                value: draft.name,
                max: nameMax,
                near: nameNear,
                wrong: wrong[BotField.name],
                fixed: isSending,
                focusNode: _name,
                onChanged: (value) {
                  _typing.typed();
                  _change(BotField.name, (draft, _) => draft.copyWith(name: value));
                },
                onEnter: _job.requestFocus,
              ),
              const SizedBox(height: 15),
              LineField(
                label: words.job.label,
                value: draft.job,
                max: jobMax,
                near: jobNear,
                wrong: wrong[BotField.job],
                fixed: isSending,
                action: TextInputAction.done,
                focusNode: _job,
                onChanged: (value) {
                  _typing.typed();
                  _change(BotField.job, (draft, _) => draft.copyWith(job: value));
                },
                onEnter: _make,
              ),
              const SizedBox(height: 15),
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: ExcludeSemantics(
                  excluding: existing,
                  child: Text(words.folder.label, style: TextStyles.hintStrong),
                ),
              ),
              FolderButton(
                focusNode: _folder,
                label: '${words.folder.label} ${pickedAloud(folder, fresh: freshNow)}',
                wrong: wrong[BotField.folder],
                onChoose: existing ? () => isSending ? null : onFolder() : null,
                child: pickedFolder(existing ? folder : const FreshPick(), fresh: freshNow),
              ),
              if (wrong[BotField.folder] == null) Touches(folder),
              if (folder is! FreshPick)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: SmallButtons(
                    children: [
                      SmallButton(
                        words.folder.useFresh,
                        onPress: () {
                          _change(BotField.folder, (draft, _) => draft.copyWith(folder: (const FreshPick(),)));
                          _folder.requestFocus();
                        },
                      ),
                    ],
                  ),
                ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.only(top: 22),
          child: SheetRows(
            children: [
              Fold(
                icon: Pic.acts,
                name: t.work.title,
                says: Text(workInShort(draft.work)),
                open: _works,
                onToggle: () => setState(() {
                  _works = !_works;
                  _part = null;
                }),
              ),
              if (_works)
                ...workFolds(
                  work: draft.work,
                  can: can,
                  open: _part,
                  onOpen: (part) => setState(() => _part = part),
                  onChange: (work) => _change(null, (draft, _) => draft.copyWith(work: work)),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

/// What is said under each field is the same.
bool sameWords(Map<BotField, String> a, Map<BotField, String> b) =>
    a.length == b.length && a.entries.every((each) => b[each.key] == each.value);

/// Under the bot: its face part by part, or another one at random.
class FaceButtons extends StatelessWidget {
  const FaceButtons({required this.face, required this.isOff, required this.onFace, required this.onDraw, super.key});
  final FocusNode face;
  final bool isOff;
  final VoidCallback onFace;
  final VoidCallback onDraw;

  @override
  Widget build(BuildContext context) => SmallButtons(
    centred: true,
    children: [
      SmallButton(t.newBot.look.change, pic: Pic.pencil, off: isOff, focusNode: face, onPress: onFace),
      SmallButton(t.newBot.look.draw, pic: Pic.die, off: isOff, onPress: onDraw),
    ],
  );
}
