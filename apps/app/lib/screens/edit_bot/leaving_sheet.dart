import 'dart:ui' show SemanticsRole;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState, FoldieStill;

import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/press.dart';
import '../../ui/still.dart';
import '../../ui/toast.dart';
import '../../words/channel_editor_pt_br.dart';
import '../../words/words.dart';
import '../bot_folder/folder_trail.dart';
import 'bot_pages.dart';

final _words = channelEditorWords.leaving;

typedef _Shows = ({Bot bot, BotEdit edit, BotSettings? now, BotChanges changes, bool isAtWork, bool isSaving});

/// "pasta e modelo", of what [changes] has.
String namesOfParts(BotChanges changes) => channelEditorWords.who.listed([
  for (final (name, value) in [
    (t.newBot.name.label, changes.name),
    (t.newBot.job.label, changes.job),
    (channelEditorWords.leaving.face, changes.look),
    (channelEditorWords.leaving.folder, changes.folder),
    (t.work.strength.name, changes.strength),
    (t.work.acts.name, changes.acts),
    (t.work.publishes.name, changes.publishes),
  ])
    if (value != null) name.toLowerCase(),
]);

/// What of [changes] is not in [ready]: it waits for the work of the bot.
BotChanges _waits(BotChanges changes, {required BotChanges ready}) => BotChanges(
  look: ready.look == null ? changes.look : null,
  name: ready.name == null ? changes.name : null,
  job: ready.job == null ? changes.job : null,
  folder: ready.folder == null ? changes.folder : null,
  strength: ready.strength == null ? changes.strength : null,
  acts: ready.acts == null ? changes.acts : null,
  publishes: ready.publishes == null ? changes.publishes : null,
);

/// What the owner changed in the bot, from what to what, and whether to save it before they go. On a phone it is at the
/// foot of the window, and elsewhere in the middle.
class LeavingSheet extends StatefulWidget {
  const LeavingSheet({required this.onStay, super.key});
  final VoidCallback onStay;

  @override
  State<LeavingSheet> createState() => _LeavingSheetState();
}

class _LeavingSheetState extends State<LeavingSheet> {
  final _scope = FocusScopeNode(debugLabel: 'the question about the changes');

  @override
  void dispose() {
    _scope.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event.logicalKey != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
    if (event is KeyDownEvent) widget.onStay();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => BlockSemantics(
    child: Closes(
      onClose: widget.onStay,
      child: FocusScope(node: _scope, autofocus: true, onKeyEvent: _key, child: _question()),
    ),
  );

  Widget _question() => ValueListenableBuilder(
    valueListenable: BotPages.of(context).leaving,
    builder: (context, leaving, _) => leaving == null
        ? const SizedBox.shrink()
        : Select(
            (state) => _shows(state, leaving),
            builder: (context, shows, _) =>
                shows == null ? const SizedBox.shrink() : _Sheet(leaving: leaving, shows: shows, onStay: widget.onStay),
          ),
  );

  static _Shows? _shows(ClientState state, Leaving leaving) {
    final botId = leaving.here.botId;
    final (bot, edit) = (botById(state, botId), state.edit);
    if (bot == null || edit == null || edit.botId != botId) return null;
    return (
      bot: bot,
      edit: edit,
      now: state.settings[botId]?.settings,
      changes: changesOf(state, edit),
      isAtWork: isAtWork(bot),
      isSaving: leaving.isSaving,
    );
  }
}

class _Sheet extends StatelessWidget {
  const _Sheet({required this.leaving, required this.shows, required this.onStay});
  final Leaving leaving;
  final _Shows shows;
  final VoidCallback onStay;

  /// At most, in a window with more.
  static const _wide = 440.0;

  void _save(BuildContext context) {
    final (:client, :state) = (client: ClientScope.of(context).client, state: ClientScope.of(context).state);
    final pages = BotPages.of(context);
    final edit = state.edit;
    if (edit == null) return;
    if (wrongInEdit(state, edit).isNotEmpty) {
      final router = RouterScope.of(context);
      onStay();
      router.go(leaving.here.at(.all), beside: true);
      pages.marksWrong.value = true;
      return;
    }
    // Before it is asked for: a client with no connection answers at once.
    final waits = _waits(shows.changes, ready: readyIn(shows.bot, shows.changes));
    pages.leaving.value = leaving.saves(waits.isEmpty ? null : _words.savedBut(namesOfParts(waits)));
    if (!client.saveEdit()) onStay();
  }

  void _drop(BuildContext context) {
    Toaster.of(context).say(_words.nothingChanged(isolate(shows.bot.name)));
    ClientScope.of(context).client.dropEdit();
    BotPages.of(context).leaving.value = null;
    leaving.go();
  }

  @override
  Widget build(BuildContext context) {
    final _Shows(:bot, :edit, :changes, :isAtWork, :isSaving) = shows;
    final ready = readyIn(bot, changes);
    final rows = _rows(context);
    final title = ready.isEmpty ? _words.cannot(rows.length) : _words.asks(rows.length, isolate(bot.name));
    final isPhone = !context.shellWidth.beside;
    // A press that began before the sheet was there, or before it said this, does not count.
    final about = '${bot.botId.value} ${changesText(changes)} $isAtWork';
    final look = edit.changes.look ?? bot.look;
    Widget still(Widget face, VoidCallback onPress) =>
        StillPress(about: about, onPress: onPress, radius: MainFace.radius, child: face);
    final save = ready.isEmpty
        ? MainButton(_words.stay, onPress: onStay)
        : isSaving
        ? MainButton(t.editBot.saving, busy: true, onPress: () {})
        : ready.folder != null
        ? still(MainFace(_words.saveAndMove), () => _save(context))
        : MainButton(rows.any((row) => row.waits) ? _words.saveRest : _words.save, onPress: () => _save(context));
    final danger = context.fold.color.stoppedTalk;
    final sheet = Semantics(
      container: true,
      explicitChildNodes: true,
      scopesRoute: true,
      namesRoute: true,
      role: SemanticsRole.dialog,
      label: title,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: context.fold.color.sheet,
          borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetCorner)),
          border: Border.all(color: context.fold.color.edge),
          boxShadow: const [BoxShadow(color: Color(0x33000000), offset: Offset(0, 12), blurRadius: 40)],
        ),
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(17, 20, 17, 12),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 0, 4, 12),
                child: Semantics(header: true, child: Text(title, style: TextStyles.title)),
              ),
              DecoratedBox(
                decoration: BoxDecoration(
                  color: context.fold.color.wash,
                  borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetRadius)),
                ),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 14),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final (at, row) in rows.indexed) ...[
                        if (at > 0) SizedBox(height: 1, child: ColoredBox(color: context.fold.color.divider)),
                        Padding(padding: const EdgeInsets.symmetric(vertical: 11), child: row.child),
                      ],
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 14),
              save,
              if (!ready.isEmpty) ...[
                const SizedBox(height: 8),
                Press(
                  onPress: onStay,
                  radius: MainFace.radius,
                  child: MainFace(_words.stay, look: MainLook.faint),
                ),
              ],
              if (!isSaving)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: still(
                    ConstrainedBox(
                      constraints: const BoxConstraints(minHeight: Sizes.action),
                      child: Center(
                        heightFactor: 1,
                        child: Text(
                          _words.drop,
                          textAlign: TextAlign.center,
                          style: TextStyles.strong.copyWith(color: danger),
                        ),
                      ),
                    ),
                    () => _drop(context),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    return TalkGround(
      paint: paintOf(look),
      child: TweenAnimationBuilder(
        tween: Tween<double>(begin: 0, end: 1),
        duration: Motion.of(context, Motion.menu),
        curve: Motion.menuCurve,
        builder: (context, way, sheet) => Stack(
          fit: StackFit.expand,
          children: [
            Semantics(
              container: true,
              button: true,
              label: _words.stay,
              onTap: onStay,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                excludeFromSemantics: true,
                onTap: onStay,
                child: Opacity(
                  opacity: way,
                  child: ColoredBox(color: context.fold.color.veil),
                ),
              ),
            ),
            SafeArea(
              minimum: const EdgeInsets.all(10),
              child: Align(
                alignment: isPhone ? Alignment.bottomCenter : Alignment.center,
                child: Opacity(
                  opacity: way,
                  child: Transform.translate(offset: Offset(0, (1 - way) * (isPhone ? 60 : 12)), child: sheet),
                ),
              ),
            ),
          ],
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _wide),
          child: sheet,
        ),
      ),
    );
  }

  /// All of what changed, in the order of the page.
  List<({Widget child, bool waits})> _rows(BuildContext context) {
    final _Shows(:bot, :now, :changes, :isAtWork) = shows;
    final BotChanges(:name, :job, :look, :folder, :strength, :acts, :publishes) = changes;
    final color = context.fold.color;
    final small = TextStyles.hint.copyWith(color: context.talk.support);
    Widget note(String says, {bool locked = false}) => Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 7,
        children: [
          if (locked) PicIcon(Pic.lock, size: 15, color: context.talk.support),
          Expanded(
            child: Text(says, style: locked ? small : small.copyWith(color: color.stoppedTalk)),
          ),
        ],
      ),
    );
    ({Widget child, bool waits}) row(String label, String from, String to, {bool waits = false, String? loses}) => (
      waits: waits,
      child: MergeSemantics(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(label, style: small),
            const SizedBox(height: 2),
            // The line through what was there is not read out.
            Semantics(
              label: _words.fromTo(from, to),
              excludeSemantics: true,
              child: Text.rich(
                TextSpan(
                  children: [
                    TextSpan(
                      text: from,
                      style: TextStyle(color: context.talk.support, decoration: TextDecoration.lineThrough),
                    ),
                    const TextSpan(text: ' → '),
                    TextSpan(text: to),
                  ],
                ),
                style: TextStyles.body,
              ),
            ),
            if (waits) note(t.editBot.locked(isolate(bot.name)), locked: true) else if (loses != null) note(loses),
          ],
        ),
      ),
    );
    String said(String text, String none) => isGiven(text) ? isolate(displayName(text)) : none;
    String trail(FolderPath? path) => path == null ? _words.folderNow : writtenPath(path);
    String choice<T extends Object>(Object? value, String Function(T) named) =>
        value is T ? named(value) : _words.other;
    Widget face(Look of, double size) =>
        FoldieStill(look: lookOf(of), state: FoldieState.idle, name: '', size: size, decorative: true);
    return [
      if (name != null) row(t.newBot.name.label, isolate(bot.name), said(name, _words.noName)),
      if (job != null) row(t.newBot.job.label, said(bot.job ?? '', _words.noJob), said(job, _words.noJob)),
      if (look != null)
        (
          waits: false,
          child: Row(
            spacing: 10,
            children: [
              Expanded(
                child: Text(_words.face, semanticsLabel: _words.faceChanges, style: small),
              ),
              face(bot.look, 30),
              const ExcludeSemantics(child: Text('→', style: TextStyles.body)),
              face(look, 36),
            ],
          ),
        ),
      if (folder != null)
        row(
          _words.folder,
          trail(now?.folder),
          trail(folder.path),
          waits: isAtWork,
          loses: t.editBot.folder.willForget(isolate(bot.name)),
        ),
      if (strength != null)
        row(
          t.work.strength.name,
          choice<StrengthKnown>(now?.strength, (of) => t.work.strength.choices(of).name),
          choice<StrengthKnown>(strength, (of) => t.work.strength.choices(of).name),
          waits: isAtWork,
        ),
      if (acts != null)
        row(
          t.work.acts.name,
          choice<ActsKnown>(now?.acts, (of) => t.work.acts.choices(of).name),
          choice<ActsKnown>(acts, (of) => t.work.acts.choices(of).name),
          waits: isAtWork,
        ),
      if (publishes != null)
        row(
          t.work.publishes.name,
          choice<PublishesKnown>(now?.publishes, (of) => t.work.publishes.choices(of).name),
          choice<PublishesKnown>(publishes, (of) => t.work.publishes.choices(of).name),
        ),
    ];
  }
}

/// All of [changes], so that a question is of these and no others.
String changesText(BotChanges changes) => [
  changes.look?.toJson(),
  changes.name,
  changes.job,
  changes.folder?.path.value,
  changes.folder?.isNew,
  changes.strength,
  changes.acts,
  changes.publishes,
].join('\n');
