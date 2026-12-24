import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/display.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../ui/channel_faces.dart';
import '../../ui/line_field.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../ui/svg_path.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';
import 'channel_bots.dart';
import 'channel_members.dart';
import 'channel_removal.dart';
import 'channel_words.dart';
import 'in_view.dart';

/// From this many letters on the field says how many there are.
const _nameNear = 60;

/// How many bots the preview names before it says how many more there are.
const _named = 3;

/// Whether there is a mouse, and so a keyboard that does not take half of the screen.
bool hasMouse() => switch (defaultTargetPlatform) {
  TargetPlatform.linux || TargetPlatform.macOS || TargetPlatform.windows => true,
  _ => RendererBinding.instance.mouseTracker.mouseIsConnected,
};

/// What the service has of the channel to answer.
enum _Doing { nothing, saving, removing }

/// What the header and the foot show.
typedef _Head = ({String? name, int bots, _Doing doing, bool isStopped, String missing, bool hasButtons});

/// What is filled in of a channel: its name, the bots in it, and at the top how the home will show it.
class ChannelForm extends StatefulWidget {
  const ChannelForm(this.channelId, {super.key});

  /// Null: a new one.
  final ChannelId? channelId;

  @override
  State<ChannelForm> createState() => _ChannelFormState();
}

class _ChannelFormState extends State<ChannelForm> {
  late final Shown _shown = ClientScope.of(context);

  /// On a phone the keyboard does not jump up by itself.
  late final bool _startsAtName = _isNew && hasMouse();
  final _name = FocusNode(debugLabel: 'the name of the channel');
  final _ground = FocusNode(debugLabel: 'the page of the channel', skipTraversal: true);

  /// The owner tried to save it with this name as it is.
  final _tried = ValueNotifier(false);
  ChannelAct? _act;

  bool get _isNew => widget.channelId == null;

  @override
  void initState() {
    super.initState();
    _act = _shown.client.state.channelActs[widget.channelId];
    _shown.addListener(_heard);
    // `autofocus` gives way to what already has the focus, such as the button that led here.
    if (_startsAtName) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _name.requestFocus();
      });
    }
  }

  @override
  void dispose() {
    _shown.removeListener(_heard);
    _name.dispose();
    _ground.dispose();
    _tried.dispose();
    super.dispose();
  }

  void _heard() {
    final act = _shown.client.state.channelActs[widget.channelId];
    if (identical(act, _act)) return;
    _act = act;
    if (_isTaken(act)) _name.requestFocus();
  }

  static bool _isTaken(ChannelAct? act) => act?.status == const Failed(Rejected(CommandRejectionKnown.nameTaken));

  _Doing _doing(ClientState state) => switch (state.channelActs[widget.channelId]) {
    ChannelAct(command: RemoveChannel(), status: Sending()) => _Doing.removing,
    ChannelAct(command: RemoveChannel()) => _Doing.nothing,
    // One that was made is not on this page any more, as soon as the space has it.
    ChannelAct(status: Sending() || Accepted()) => _Doing.saving,
    _ => _Doing.nothing,
  };
  bool _isBusy(ClientState state) => _doing(state) != _Doing.nothing;

  /// The act that the service did not do. The name says by itself that it is taken.
  ChannelAct? _stopped(ClientState state) {
    final act = state.channelActs[widget.channelId];
    return act != null && act.status is Failed && act.command is! RemoveChannel && !_isTaken(act) ? act : null;
  }

  _Head _head(ClientState state) {
    final draft = state.channelDraft;
    return (
      name: draft?.of?.name,
      bots: draft?.of?.botIds.length ?? 0,
      doing: _doing(state),
      isStopped: _stopped(state) != null,
      missing: draft == null ? '' : missingText(draft),
      hasButtons: _isNew || draft != null && isChannelChanged(draft),
    );
  }

  String? _wrong(ClientState state, {required bool tried}) {
    final draft = state.channelDraft;
    if (draft == null) return null;
    final holder = channelNamed(state, draft.of, draft.name);
    if (_isTaken(state.channelActs[widget.channelId]) || tried && holder != null) {
      return holder == null
          ? t.refusal(CommandRejectionKnown.nameTaken)
          : t.channelPage.taken(calledChannel(holder.name!));
    }
    return tried && missingIn(draft).name ? t.newBot.wrong.name.quick : null;
  }

  void _save() {
    final state = _shown.state;
    final draft = state.channelDraft;
    if (draft == null || _isBusy(state)) return;
    final missing = missingText(draft);
    if (missingIn(draft).name || channelNamed(state, draft.of, draft.name) != null) {
      _tried.value = true;
      _name.requestFocus();
    } else if (missing.isNotEmpty) {
      Toaster.of(context).say(missing);
    } else {
      _shown.client.saveChannel();
    }
  }

  void _reset() {
    if (_isBusy(_shown.state)) return;
    _shown.client.resetChannel();
    _tried.value = false;
    // The button goes, and must not take the focus with it.
    _ground.requestFocus();
    Toaster.of(context).say(t.channelPage.wasReset);
  }

  void _write(String name) {
    _tried.value = false;
    _shown.client.changeChannel((draft) => draft.copyWith(name: name));
  }

  void _toggle(BotId botId) => _shown.client.changeChannel((draft) => toggled(draft, botId));

  @override
  Widget build(BuildContext context) {
    final body = _body(context);
    return Select(_head, child: body, builder: (context, head, body) => _page(context, head, body!));
  }

  Widget _page(BuildContext context, _Head head, Widget body) {
    final words = t.channelPage;
    final busy = head.doing != _Doing.nothing;
    final inHeader = context.shellWidth.placesAside;
    final main = MainButton(
      switch (head.doing) {
        _Doing.saving => _isNew ? words.making : words.saving,
        _ when head.isStopped => t.newBot.again,
        _ => _isNew ? words.make : words.save,
      },
      onPress: _save,
      busy: busy,
      faint: head.missing.isNotEmpty,
      inHeader: inHeader,
    );
    final reset = _isNew ? null : QuietButton(words.reset, onPress: _reset, off: busy, inHeader: inHeader);
    final missing = head.missing.isEmpty
        ? null
        : Text(
            head.missing,
            textAlign: inHeader ? TextAlign.end : TextAlign.center,
            style: TextStyles.hint.copyWith(color: context.talk.support),
          );
    return PageFrame(
      title: _isNew ? words.title : words.edit(calledChannel(head.name ?? '')),
      under: switch (head.doing) {
        _Doing.saving => _isNew ? words.making : words.saving,
        _Doing.removing => words.removing,
        _Doing.nothing => _isNew ? null : t.channel.members(head.bots),
      },
      back: t.newBot.back,
      onBack: RouterScope.of(context).up,
      focused: !_startsAtName,
      scrollFocus: _ground,
      aside: !inHeader || !head.hasButtons
          ? null
          : Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final part in [?missing, ?reset, main])
                  Flexible(
                    child: Padding(padding: const EdgeInsets.only(left: 12), child: part),
                  ),
              ],
            ),
      foot: inHeader || !head.hasButtons
          ? null
          : Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (missing != null) Padding(padding: const EdgeInsets.only(bottom: 8), child: missing),
                main,
                ?reset,
              ],
            ),
      child: body,
    );
  }

  // It is painted once and moved, and not painted again at each step of a scroll: the bots may be a hundred.
  Widget _body(BuildContext context) => RepaintBoundary(
    child: Padding(
      // With what the page leaves, the room of the design.
      padding: EdgeInsets.only(bottom: roomUnderRemoval(context) - 20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Select(
            _stopped,
            builder: (context, act, _) =>
                act == null ? const SizedBox.shrink() : _Stopped(act, key: ObjectKey(act.commandId)),
          ),
          const _Preview(),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 15, 16, 0),
            child: ValueListenableBuilder(
              valueListenable: _tried,
              builder: (context, tried, _) => Select(
                (state) =>
                    (name: state.channelDraft?.name ?? '', wrong: _wrong(state, tried: tried), isBusy: _isBusy(state)),
                builder: (context, now, _) => LineField(
                  value: now.name,
                  focusNode: _name,
                  label: t.channelPage.name,
                  prefix: '#',
                  max: channelNameMax,
                  near: _nameNear,
                  wrong: now.wrong,
                  fixed: now.isBusy,
                  onChanged: _write,
                  // On a phone the keyboard gives its room to the bots.
                  onEnter: () {
                    if (!hasMouse()) _name.unfocus();
                  },
                ),
              ),
            ),
          ),
          ChannelMembers(isBusy: _isBusy, onToggle: _toggle),
          if (!_isNew) ChannelRemoval(isBusy: _isBusy),
        ],
      ),
    ),
  );
}

/// Why the service did not save it, and what to do now. It is at the top, and the owner may be at the end of the bots.
class _Stopped extends StatefulWidget {
  const _Stopped(this.act, {super.key});
  final ChannelAct act;

  @override
  State<_Stopped> createState() => _StoppedState();
}

class _StoppedState extends State<_Stopped> {
  @override
  void initState() {
    super.initState();
    bringIntoView(context, margin: const EdgeInsets.only(top: 12));
  }

  @override
  Widget build(BuildContext context) {
    final failed = t.channelPage.failed;
    final ChannelAct(:command, :status) = widget.act;
    final reason = (status as Failed).reason;
    final kept = command is MakeChannel ? failed.notMade : failed.notSaved;
    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 0, 10, 6),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: context.fold.color.sheet,
          borderRadius: const BorderRadius.all(Radius.circular(14)),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 4,
            children: [
              Trouble(whyNotDone(command, reason)),
              Text(
                reason == const Rejected(CommandRejectionKnown.tooMany) ? '$kept ${failed.makeRoom}' : kept,
                style: TextStyles.hint,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The channel as a row of the home.
class _Preview extends StatelessWidget {
  const _Preview();

  static const _faceStart = 8.0;

  @override
  Widget build(BuildContext context) {
    final words = t.channelPage;
    final color = context.fold.color;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: words.preview,
      child: SheetRows(
        under: 0,
        children: [
          Select(
            (state) => botsOf(state, state.channelDraft?.botIds ?? const []),
            same: sameBots,
            builder: (context, bots, _) {
              final names = [for (final bot in bots.take(_named)) isolate(bot.name)];
              return SheetRow(
                padding: const EdgeInsets.fromLTRB(_faceStart, 6, 12, 6),
                faceWidth: Sizes.rowTextStart - _faceStart,
                face: SizedBox.square(
                  dimension: Sizes.rowFace,
                  child: switch (bots) {
                    [] => Center(
                      child: CustomPaint(size: const Size.square(38), painter: _NoFace(color.line)),
                    ),
                    [final only] => Center(child: Avatar.still(atRest(only), size: Sizes.rowBot)),
                    _ => ChannelFaces([for (final bot in bots) bot.botId], around: color.sheet),
                  },
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Select(
                      (state) => state.channelDraft?.name ?? '',
                      builder: (context, name, _) => switch (displayName(tidy(name))) {
                        '' => Text(
                          words.placeholder,
                          maxLines: 1,
                          style: TextStyles.body.copyWith(color: context.talk.dates),
                        ),
                        final called => Said(t.channel.named(called), style: TextStyles.strong, lines: 1),
                      },
                    ),
                    Text(
                      bots.isEmpty
                          ? words.nobody
                          : t.newBot.list([...names, if (bots.length > _named) words.more(bots.length - _named)]),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyles.hint.copyWith(color: color.hintStrong),
                    ),
                  ],
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}

/// Where the faces will be: an empty sheet.
class _NoFace extends CustomPainter {
  const _NoFace(this.color);
  final Color color;

  static const _dash = 3.4;
  static final _lines = _dashed('M9 3h20a6 6 0 0 1 6 6v17l-9 9H9a6 6 0 0 1-6-6V9a6 6 0 0 1 6-6Z')
    ..addPath(_dashed('M35 26h-6a3 3 0 0 0-3 3v6'), Offset.zero);

  static Path _dashed(String path) {
    final dashes = Path();
    for (final line in svgPath(path).computeMetrics()) {
      for (var at = 0.0; at < line.length; at += 2 * _dash) {
        dashes.addPath(line.extractPath(at, at + _dash), Offset.zero);
      }
    }
    return dashes;
  }

  @override
  void paint(Canvas canvas, Size size) => canvas.drawPath(
    _lines,
    Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.6
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round,
  );

  @override
  bool shouldRepaint(_NoFace old) => old.color != color;
}
