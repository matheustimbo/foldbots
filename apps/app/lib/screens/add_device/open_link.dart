import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/press.dart';
import '../../ui/still.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../devices/facts.dart';
import '../devices/time_left.dart';
import 'link_card.dart';
import 'qr_code.dart';

/// A link that lets another device in. What it says is a secret, so it is only drawn and copied from here: no log, no
/// address of the app and nothing the device keeps has it.
class OpenLink extends StatefulWidget {
  const OpenLink(this.link, {super.key});
  final LinkOpen link;

  @override
  State<OpenLink> createState() => _OpenLinkState();
}

class _OpenLinkState extends State<OpenLink> {
  late final FoldClient _client = ClientScope.of(context).client;

  /// It is the same at each build: of one link neither its code nor its address changes. An app that does not know how it
  /// reaches the service cannot say that another device does.
  late final _at = linkAt(widget.link.address, _client.origin ?? 'http://localhost', widget.link.code);
  late final _rows = _at.hereOnly ? null : qrSquare(_at.url);

  /// The button that cancels keeps the focus while it is off.
  final _cancel = FocusNode(debugLabel: 'cancels the link');

  @override
  void dispose() {
    _cancel.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final link = widget.link;
    final talk = context.talk;
    final aside = TextStyles.hint.copyWith(color: talk.support, height: 22 / 15);
    final rows = _rows;
    final (:url, :hereOnly) = _at;
    return LayoutBuilder(
      builder: (context, room) => LinkCard(
        isWide: context.shellWidth.placesAside && LinkCard.fits(context, room.maxWidth),
        aside: SecondsLeft(until: link.endsAt, builder: (context, seconds) => _Lasts(seconds!)),
        says: hereOnly ? t.link.hereOnly.says : (rows == null ? t.link.noCode : t.link.point),
        code: rows == null ? null : (size) => QrCode(rows, size: size),
        then: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (rows != null) ...[Text(t.link.then), const SizedBox(height: 6)],
            Text(hereOnly ? t.link.hereOnly.hint : t.link.network, style: aside),
          ],
        ),
        or: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (rows != null) Semantics(header: true, child: Text(t.link.or, style: TextStyles.hintStrong)),
            CopyBox(text: url.replaceFirst(RegExp('^https://'), ''), value: url, copied: t.link.copied),
            const SizedBox(height: 9),
            Text(t.link.once, style: aside),
            if (link.cancel case Failed(:final reason)) ...[
              const SizedBox(height: 11),
              Trouble(t.link.notEnded(whyNot(reason))),
            ],
            const SizedBox(height: 12),
            Answers(children: [_cancelButton(isAsked: link.cancel is Sending)]),
            // Once, and not at each second.
            SecondsLeft(
              until: link.endsAt,
              builder: (context, seconds) => Aloud(seconds! <= 60 ? t.link.lastMinute : null),
            ),
          ],
        ),
      ),
    );
  }

  Widget _cancelButton({required bool isAsked}) {
    final face = AnswerFace(
      child: Wrap(
        alignment: WrapAlignment.center,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: 10,
        children: [
          if (isAsked) const Dots(),
          Text(t.link.end, style: AnswerFace.text.copyWith(color: context.talk.answerText)),
        ],
      ),
    );
    if (isAsked) {
      return Press(dim: true, onPress: () {}, focusNode: _cancel, radius: AnswerFace.radius, child: face);
    }
    return StillPress(
      about: widget.link.linkId.value,
      onPress: _client.endLink,
      focusNode: _cancel,
      radius: AnswerFace.radius,
      child: face,
    );
  }
}

class _Lasts extends StatelessWidget {
  const _Lasts(this.seconds);
  final int seconds;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 7,
    children: [
      TimeRing(seconds: seconds, color: context.talk.support),
      Text(
        '${t.link.lasts} ${minutesLeft(seconds)}',
        style: const TextStyle(fontFeatures: [FontFeature.tabularFigures()]),
      ),
    ],
  );
}
