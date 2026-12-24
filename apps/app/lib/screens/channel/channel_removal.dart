import 'dart:convert';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/router.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/fold.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/rows.dart';
import '../../words/words.dart';
import 'channel_words.dart';
import 'in_view.dart';
import 'part_name.dart';

/// The room kept under the row for the button that takes the question back: nothing moves when that one comes, and a page
/// that is scrolled takes the question back. It grows with the font, as the buttons do.
double roomUnderRemoval(BuildContext context) => MediaQuery.textScalerOf(context).scale(72);

typedef _Removal = ({ChannelId? channelId, String called, String about, int bots, bool isBusy, ChannelAct? act});

/// Removing the channel: what goes, what stays, and the button that asks for a second press.
class ChannelRemoval extends StatefulWidget {
  const ChannelRemoval({required this.isBusy, super.key});

  /// Whether nothing can be changed now.
  final bool Function(ClientState state) isBusy;

  @override
  State<ChannelRemoval> createState() => _ChannelRemovalState();
}

class _ChannelRemovalState extends State<ChannelRemoval> {
  late final AppRouter _router = RouterScope.of(context);
  final _asking = Asking.standing();
  final _out = FocusNode(debugLabel: 'the way out of the question');
  bool _asked = false;
  bool _open = false;

  @override
  void initState() {
    super.initState();
    _asking.addListener(_heard);
  }

  @override
  void dispose() {
    if (_asked) _router.closed(_takeBack);
    _asking.dispose();
    _out.dispose();
    super.dispose();
  }

  void _takeBack() => _asking.stop();

  /// The device's back takes the question back before it leaves the page. Escape does so by itself.
  void _heard() {
    if (_asking.isAsking == _asked) return;
    _asked = _asking.isAsking;
    if (_asked) return _router.opened(_takeBack);
    _router.closed(_takeBack);
    // The way out goes with the question, and must not take the focus with it.
    if (_out.hasFocus) _asking.cancel();
  }

  void _toggle() {
    _asking.stop();
    setState(() => _open = !_open);
    if (_open) bringIntoView(context, margin: EdgeInsets.only(bottom: roomUnderRemoval(context)));
  }

  _Removal _pick(ClientState state) {
    final of = state.channelDraft?.of;
    final act = state.channelActs[of?.channelId];
    final called = calledChannel(of?.name ?? '');
    return (
      channelId: of?.channelId,
      called: called,
      // All that the page shows of the channel: when that changes, it has to be asked again.
      about: jsonEncode([
        of?.channelId.value,
        called,
        [for (final id in of?.botIds ?? const <BotId>[]) id.value]..sort(),
      ]),
      bots: of?.botIds.length ?? 0,
      isBusy: widget.isBusy(state),
      act: act?.command is RemoveChannel ? act : null,
    );
  }

  @override
  Widget build(BuildContext context) {
    final words = t.channelPage.removal;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PartName(words.title),
        SheetRows(
          under: 0,
          children: [
            Fold(
              icon: Pic.bin,
              name: words.name,
              says: Text(words.says),
              open: _open,
              onToggle: _toggle,
              child: Select(
                _pick,
                builder: (context, removal, _) {
                  _asking.about(removal.isBusy ? null : removal.about);
                  _heard(); // it does not say that it stopped asking for that
                  return ListenableBuilder(listenable: _asking, builder: (context, _) => _inside(context, removal));
                },
              ),
            ),
          ],
        ),
      ],
    );
  }

  Widget _inside(BuildContext context, _Removal removal) {
    final words = t.channelPage.removal;
    final stopped = context.fold.color.stoppedTalk;
    final asks = _asking.isAsking;
    final reason = switch (removal.act?.status) {
      Failed(:final reason) when !asks => reason,
      _ => null,
    };
    TableRow line(String name, String what, [Color? color]) => TableRow(
      children: [
        Padding(
          padding: const EdgeInsets.only(right: 14),
          child: Text(name, style: TextStyles.hintStrong.copyWith(color: color)),
        ),
        Text(what, style: TextStyles.hint),
      ],
    );
    const space = TableRow(children: [SizedBox(height: 7), SizedBox(height: 7)]);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Table(
          columnWidths: const {0: IntrinsicColumnWidth(), 1: FlexColumnWidth()},
          children: [
            line(words.goes, words.goesWhat, stopped),
            if (removal.bots > 0) ...[space, line(words.stays, words.staysWhat(removal.bots))],
          ],
        ),
        if (reason != null)
          Padding(
            padding: const EdgeInsets.only(top: 11),
            child: Trouble(words.failed(whyNotDone(const RemoveChannel(channelId: ChannelId('')), reason))),
          ),
        const SizedBox(height: 13),
        _button(context, removal, failed: reason != null),
        if (asks) ...[const SizedBox(height: 4), QuietButton(words.cancel, focusNode: _out, onPress: _asking.cancel)],
        Aloud(asks ? t.devices.again : (_asking.wasWithdrawn ? t.confirm.withdrawn : null)),
      ],
    );
  }

  Widget _button(BuildContext context, _Removal removal, {required bool failed}) {
    final words = t.channelPage.removal;
    final talk = context.talk;
    final stopped = context.fold.color.stoppedTalk;
    final asks = _asking.isAsking;
    final removing = removal.act?.status is Sending;
    final says = removing
        ? t.channelPage.removing
        : asks
        ? words.confirm
        : failed
        ? words.again
        : words.remove(removal.called);
    const radius = BorderRadius.all(Radius.circular(12));
    final face = DecoratedBox(
      decoration: BoxDecoration(
        color: asks ? null : context.fold.color.removeButton,
        borderRadius: radius,
        border: asks ? Border.all(color: stopped, width: 2) : null,
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.answer),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            spacing: 10,
            children: [
              if (removing) Dots(color: talk.answerText),
              Flexible(
                child: Text(
                  says,
                  textAlign: TextAlign.center,
                  style: TextStyles.strong.copyWith(color: asks ? stopped : talk.answerText),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    final client = ClientScope.of(context).client;
    // While nothing can be done it stays the same button, which keeps the focus that it has.
    return Semantics(
      container: removal.isBusy,
      button: removal.isBusy ? true : null,
      enabled: removal.isBusy ? false : null,
      label: removal.isBusy ? says : null,
      excludeSemantics: removal.isBusy,
      child: AskPress(
        asking: _asking,
        radius: radius,
        onAsk: () => client.endChannelAct(removal.channelId),
        onConfirm: removal.isBusy ? () {} : () => client.removeChannel(removal.channelId!),
        child: face,
      ),
    );
  }
}
