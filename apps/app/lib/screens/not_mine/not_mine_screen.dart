import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/notices.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/plate.dart';
import '../../ui/rows.dart';
import '../../ui/still.dart';
import '../../ui/toast.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../devices/wide_card.dart';
import 'not_mine_watch.dart';
import 'told.dart';

/// The owner does not know who put a bot in a folder of theirs: what to do, in order. The notice stays until they say
/// that it is solved, and the service that it is dismissed. `NotMine.tsx`.
class NotMineScreen extends StatefulWidget {
  const NotMineScreen({super.key});

  @override
  State<NotMineScreen> createState() => _NotMineScreenState();
}

class _NotMineScreenState extends State<NotMineScreen> {
  /// The button keeps the focus while it is off.
  final _solved = FocusNode(debugLabel: 'the notice is solved');

  @override
  void dispose() {
    _solved.dispose();
    super.dispose();
  }

  void _solve(Told told) {
    final shown = ClientScope.of(context);
    // It would go out later, when the owner may have thought again.
    if (shown.state.status != ConnectionStatus.live) return Toaster.of(context).say(t.folderNotice.page.noContact);
    Solving.of(context).value = FolderNotices(told.all, own: told.isOwn);
    shown.client.noticeBots(told.held);
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: Solving.of(context),
    builder: (context, asked, _) => Select(
      (state) => switch (asked ?? firstFolderNotice(state)) {
        null => null,
        final notices => Told.of(state, notices),
      },
      builder: (context, told, _) {
        // The shell shows the list in its place.
        if (told == null) return ColoredBox(color: context.talk.background, child: const SizedBox.expand());
        return ReadsBehind(
          told.isOwn ? told.all : const [],
          child: PageFrame(
            title: t.folderNotice.label,
            back: t.folderNotice.page.back,
            onBack: RouterScope.of(context).up,
            foot: _foot(context, told, isAsked: asked != null),
            child: _NotMinePage(told),
          ),
        );
      },
    ),
  );

  Widget _foot(BuildContext context, Told told, {required bool isAsked}) {
    if (told.isOwn) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Text(
          t.folderNotice.onAnother,
          style: TextStyles.hint.copyWith(color: context.talk.support),
          textAlign: TextAlign.center,
        ),
      );
    }
    final says = t.folderNotice.page.solved;
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: context.shellWidth.beside ? 648 : double.infinity),
        child: isAsked
            ? MainButton(says, onPress: () {}, busy: true, focusNode: _solved)
            : StillPress(
                about: told.about,
                onPress: () => _solve(told),
                focusNode: _solved,
                radius: MainFace.radius,
                child: MainFace(says),
              ),
      ),
    );
  }
}

class _NotMinePage extends StatelessWidget {
  const _NotMinePage(this.told);
  final Told told;

  @override
  Widget build(BuildContext context) {
    final words = t.folderNotice.page;
    final first = told.bots.first;
    final (bot, folder) = (isolate(first.name), isolate(first.folder));
    final hint = TextStyles.hint.copyWith(color: context.fold.color.hint);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 14),
          child: WideCard(
            icon: Pic.stop,
            head: words.head,
            wrong: true,
            says: told.bots.length > 1
                ? words.several(told.bots.length)
                : first.isRemoved
                ? words.worked(bot, folder)
                : words.works(bot, folder),
            body: (sentence) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                sentence,
                const SizedBox(height: 8),
                Now((context, now) => Text(words.by(isolate(told.deviceName), onDayAt(told.at, now)))),
                WaitingBehind(told.all),
              ],
            ),
          ),
        ),
        NotMineRows(told),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 16),
          child: Text(words.look, style: hint),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(22, 0, 22, 16),
          child: Text(words.stolen, style: hint),
        ),
      ],
    );
  }
}

/// What the owner can do now, one a row, and what is done already.
class NotMineRows extends StatelessWidget {
  const NotMineRows(this.told, {super.key});
  final Told told;

  @override
  Widget build(BuildContext context) {
    final words = t.folderNotice.page;
    final device = isolate(told.deviceName);
    final isAlone = told.bots.length == 1;
    final router = RouterScope.of(context);
    final beside = context.shellWidth.beside;
    return SheetRows(
      under: 0,
      children: [
        if (told.isDeviceIn)
          _Row(
            Pic.phone,
            words.removeDevice,
            words.stopsAtOnce(device),
            onPress: () {
              OpenDevice.of(context).value = told.device;
              router.go(FixedRoute.devices, beside: beside);
            },
          )
        else
          _Row(Pic.phone, words.deviceLeft(device), words.cannotEnter),
        ?_pause(context),
        for (final (botId: _, :name, :folder, :isRemoved, isPaused: _, :talk) in told.bots)
          if (isRemoved)
            _Row(Pic.bin, words.botLeft(isolate(name)), words.stayed)
          else if (talk != null)
            _Row(
              Pic.talk,
              isAlone ? words.read : words.readOf(isolate(name)),
              isAlone ? words.inTalk(isolate(name)) : isolate(folder),
              onPress: () => router.go(TalkRoute(talk), beside: beside),
            ),
      ],
    );
  }

  Widget? _pause(BuildContext context) {
    final words = t.pauseThem;
    final there = [
      for (final bot in told.bots)
        if (!bot.isRemoved) bot,
    ];
    if (!told.canPause || there.isEmpty) return null;
    final awake = [
      for (final bot in there)
        if (!bot.isPaused) bot.botId,
    ];
    final name = isolate(there.first.name);
    if (awake.isEmpty) {
      return _Row(Pic.pause, there.length > 1 ? words.allPaused : words.onePaused(name), words.then);
    }
    return _Row(
      Pic.pause,
      there.length > 1 ? words.all(there.length) : words.one(name),
      words.says,
      leads: false,
      onPress: () {
        final client = ClientScope.of(context).client;
        for (final botId in awake) {
          client.setPaused(botId, paused: true);
        }
      },
    );
  }
}

class _Row extends StatelessWidget {
  const _Row(this.icon, this.says, this.hint, {this.onPress, this.leads = true});
  final Pic icon;
  final String says;
  final String hint;

  /// Null: it is done.
  final VoidCallback? onPress;

  /// It goes to another page.
  final bool leads;

  @override
  Widget build(BuildContext context) {
    final isDone = onPress == null;
    final color = context.talk.support;
    final row = SheetRow(
      face: Padding(padding: const EdgeInsets.only(left: 3), child: Plate(icon)),
      padding: const EdgeInsets.fromLTRB(10, 7, 12, 7),
      onPress: onPress,
      end: isDone || leads
          ? Padding(
              padding: const EdgeInsets.only(left: 10),
              child: isDone
                  ? PicIcon(Pic.check, size: 19, stroke: 2.4, color: color)
                  : PicIcon(Pic.chevronRight, size: 18, stroke: 2.2, color: color),
            )
          : null,
      child: RowWords(name: says, says: Text(hint), quiet: isDone),
    );
    return isDone ? MergeSemantics(child: row) : row;
  }
}
