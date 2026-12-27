import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../store/memory.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/act_face.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/shared_width.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';
import 'unsent.dart';

/// Why there is a band over everything.
enum BandKind {
  /// The service changes its version.
  changing,

  /// And takes longer than it should.
  late,

  /// It is back on another one, and the owner still has something to send.
  back,

  /// So has the owner, and a part of the page is gone. No other version came that is known of.
  lacks;

  String get says => switch (this) {
    changing => t.update.band.changing.says,
    late => t.update.band.late.says,
    back => t.update.band.back.says,
    lacks => t.update.band.back.hint,
  };
}

/// What the app says over everything while the service changes its version, and after: `Band.tsx`. What was open stays
/// in sight under it. It is in the first load: by then the service may not give the parts of this build any more.
class Band extends StatelessWidget {
  const Band(this.kind, {required this.onReload, super.key});
  final BandKind kind;

  /// The owner has the page of the new version loaded. It does nothing without a connection.
  final VoidCallback onReload;

  @override
  Widget build(BuildContext context) => switch (kind) {
    BandKind.changing => _Strip(
      sign: Dots.sign(size: 5, gap: 3, color: context.fold.color.text),
      says: kind.says,
      hint: t.update.band.changing.hint,
    ),
    BandKind.late => _Strip(
      sign: const PicIcon(Pic.clock, size: 21, stroke: 1.9),
      says: kind.says,
      hint: t.update.band.late.hint,
      beside: CopyBox(code: true, over: 0, text: t.update.status, copied: t.update.commandCopied),
    ),
    BandKind.back || BandKind.lacks => _Back(kind, onReload),
  };
}

class _Strip extends StatelessWidget {
  const _Strip({required this.sign, required this.says, required this.hint, this.beside});
  final Widget sign;
  final String? says;
  final String hint;

  /// Under the words on a phone.
  final Widget? beside;

  static const _wideFrom = 600.0;
  static const _sign = 21.0;
  static const _gap = 12.0;
  static const _words = 200.0;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final safe = MediaQuery.paddingOf(context);
    final wide = MediaQuery.sizeOf(context).width >= _wideFrom;
    final side = wide ? 20.0 : 16.0;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: t.update.band.label,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: talk.balloon,
          border: Border(bottom: BorderSide(color: talk.border)),
        ),
        child: Padding(
          padding: EdgeInsets.fromLTRB(side + safe.left, 9 + safe.top, side + safe.right, 11),
          child: SharedWidth(
            gap: _gap,
            lineGap: 8,
            children: [
              Share(
                from: _sign + _gap + _words,
                child: Row(
                  spacing: _gap,
                  children: [
                    SizedBox.square(
                      dimension: _sign,
                      child: Center(child: sign),
                    ),
                    Expanded(
                      child: Column(
                        mainAxisAlignment: MainAxisAlignment.center,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          if (says case final says?) Text(says, style: TextStyles.strong),
                          Text(hint, style: TextStyles.strip.copyWith(color: context.fold.color.hint)),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
              if (beside case final beside?) Share(from: wide ? null : double.infinity, of: 0, child: beside),
            ],
          ),
        ),
      ),
    );
  }
}

/// The page has to be loaded again, and waits for what the owner wrote.
class _Back extends StatefulWidget {
  const _Back(this.kind, this.onReload);
  final BandKind kind;
  final VoidCallback onReload;

  @override
  State<_Back> createState() => _BackState();
}

class _BackState extends State<_Back> {
  final _asking = Asking.standing();
  late final _shown = ClientScope.of(context);
  late final _memory = PageMemory.of(context);

  /// What the owner took elsewhere.
  String? _copied;

  @override
  void dispose() {
    _asking.dispose();
    super.dispose();
  }

  String get _text => unsentText(_memory, _shown.client.state);
  bool get _loses => _text != _copied || losesForm(_shown.client.state);

  Future<void> _copy() async {
    final toaster = Toaster.of(context);
    final text = _text;
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } on Object {
      return toaster.say(t.copy.failed);
    }
    toaster.say(t.update.band.copied);
    if (mounted) setState(() => _copied = text);
  }

  @override
  Widget build(BuildContext context) {
    final words = t.update.band;
    final asksFirst = _loses;
    final isNew = widget.kind == BandKind.back;
    _asking.about(asksFirst ? 'page' : null);
    final color = context.fold.color;
    final answer = TextStyles.hintStrong.copyWith(color: context.talk.answerText);
    return ListenableBuilder(
      listenable: _asking,
      builder: (context, _) {
        final asks = _asking.isAsking;
        return _Strip(
          sign: isNew
              ? const PicIcon(Pic.check, size: 21, stroke: 2.2)
              : const PicIcon(Pic.update, size: 21, stroke: 1.9),
          says: isNew ? words.back.says : null,
          hint: asks ? words.back.loses : words.back.hint,
          beside: Stack(
            fit: StackFit.passthrough,
            children: [
              SharedWidth(
                gap: 6,
                children: [
                  Press(
                    onPress: asks ? _asking.cancel : _copy,
                    radius: ActFace.radius,
                    child: ActFace(
                      height: Sizes.touch,
                      color: color.plate,
                      child: Text(
                        asks
                            ? t.update.offer.cancel
                            : _copied != null && _copied == _text
                            ? t.copy.copied
                            : words.copy,
                        style: answer,
                        textAlign: TextAlign.center,
                      ),
                    ),
                  ),
                  AskPress(
                    asking: _asking,
                    // They may have written more since this was built. Then it asks, at the next press.
                    onConfirm: () => !asksFirst && _loses ? setState(() {}) : widget.onReload(),
                    radius: ActFace.radius,
                    child: ActFace(
                      height: Sizes.touch,
                      color: asks ? null : color.plate,
                      ring: asks ? color.stoppedTalk : null,
                      child: Text(
                        asks ? words.confirm : words.reload,
                        style: asks ? answer.copyWith(color: color.stoppedTalk) : answer,
                        textAlign: TextAlign.center,
                      ),
                    ),
                  ),
                ],
              ),
              Positioned(left: 0, top: 0, child: Aloud(asks ? t.devices.again : null)),
            ],
          ),
        );
      },
    );
  }
}
