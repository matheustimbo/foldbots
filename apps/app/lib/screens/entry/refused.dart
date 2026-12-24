import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/time_left.dart';
import '../../words/time.dart';
import '../../words/words.dart';

/// How long the service takes no more tries, from when it says so: it does not say how long is left.
const _pause = Duration(minutes: 1);

/// Why this device gets no further, and what to do about it.
class Refused extends StatelessWidget {
  const Refused(this.entry, {super.key});
  final EntryBarred entry;

  @override
  Widget build(BuildContext context) {
    final EntryBarred(:lostText, :others) = entry;
    // A reason this build does not know leaves the device as one that was never let in.
    final why = switch (entry.why) {
      BarredByService(:final refusal) => refusal is EntryRefusalKnown ? refusal : EntryRefusalKnown.notPaired,
      BarredHere() => null,
    };
    final told = switch (entry.why) {
      BarredHere.linkCut => t.entry.refusedLinkCut,
      BarredHere.notKept => t.entry.refusedNotKept,
      BarredByService() => t.entry.refused(why!),
    };
    final isRemoved = why == EntryRefusalKnown.deviceRemoved;
    final (hint, way) = isRemoved && others != true
        ? (t.entry.removed.hint, t.entry.removed.perhaps)
        : (told.hint, told.way);

    /// No device is in, so the computer is the one way back.
    final alone = isRemoved && others == false;

    /// Whether a device is in is not known, so both ways are in view.
    final unsure = others == null && (isRemoved || why == EntryRefusalKnown.deviceExpired);
    final isFirst = why == EntryRefusalKnown.notPaired;
    final command = t.entry.command;
    return PaperCard(
      focused: true,
      icon: _icon(entry.why, why),
      head: told.head,
      says: told.says,
      wrong: why == EntryRefusalKnown.linkUsed,
      children: [
        const SizedBox(height: 8),
        Text.rich(
          TextSpan(
            text: hint,
            children: [
              if (lostText)
                TextSpan(
                  text: ' ${t.entry.lostText}',
                  style: const TextStyle(fontWeight: FontWeight.w600),
                ),
            ],
          ),
        ),
        if (alone) ...[_Way(t.entry.removed.alone), CopyBox(code: true, text: command.line, copied: command.copied)],
        if (way != null && !alone) ...[
          _Way(way, trail: [t.settings.title, t.devices.title, t.devices.add], otherwise: told.otherwise),
          _Command(isFirst ? command.nobodyIn : command.nobodyNear, startsOpen: isFirst || unsure),
        ],
        if (why == EntryRefusalKnown.tooManyAttempts) const _AfterPause(),
        if (why == EntryRefusalKnown.tooManyDevices) const _TryAgain(),
      ],
    );
  }
}

Pic _icon(Barred why, EntryRefusalKnown? known) => switch (known) {
  null => why == BarredHere.linkCut ? Pic.link : Pic.stop,
  .notPaired => Pic.letter,
  .linkUnknown || .linkExpired => Pic.link,
  .tooManyAttempts || .deviceExpired => Pic.clock,
  .linkUsed || .tooManyDevices || .invalid || .deviceRemoved => Pic.stop,
};

/// The next step, on a ground of its own.
class _Way extends StatelessWidget {
  const _Way(this.says, {this.trail = const [], this.otherwise});
  final String says;

  /// Where to press, one after the other.
  final List<String> trail;
  final String? otherwise;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return Padding(
      padding: const EdgeInsets.only(top: 15),
      child: DecoratedBox(
        decoration: BoxDecoration(color: talk.background, borderRadius: const BorderRadius.all(Radius.circular(12))),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 13),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(says, style: TextStyles.strong),
              if (trail.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 3),
                  child: Text(trail.join(' › '), style: TextStyles.hint.copyWith(color: talk.support)),
                ),
              if (otherwise case final otherwise?)
                Padding(
                  padding: const EdgeInsets.only(top: 9),
                  child: Text(otherwise, style: TextStyles.hint),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The way in with no other device at hand.
class _Command extends StatefulWidget {
  const _Command(this.asks, {required this.startsOpen});
  final String asks;
  final bool startsOpen;

  @override
  State<_Command> createState() => _CommandState();
}

class _CommandState extends State<_Command> {
  late bool _open = widget.startsOpen;

  @override
  Widget build(BuildContext context) {
    final command = t.entry.command;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Press(
          onPress: () => setState(() => _open = !_open),
          expanded: _open,
          radius: const BorderRadius.all(Radius.circular(8)),
          child: Padding(
            // As high as a finger, with its words where the React app has them.
            padding: const EdgeInsets.fromLTRB(2, 18.5, 14, 6.5),
            child: Row(
              children: [
                Expanded(child: Text(widget.asks, style: TextStyles.hintStrong)),
                RotatedBox(quarterTurns: _open ? 2 : 0, child: const PicIcon(Pic.chevronDown, size: 17, stroke: 2.2)),
              ],
            ),
          ),
        ),
        if (_open) ...[
          Padding(
            padding: const EdgeInsets.fromLTRB(2, 4, 2, 0),
            child: Text(
              command.hint,
              style: TextStyles.hint.copyWith(color: context.talk.support, height: 22 / 15),
            ),
          ),
          CopyBox(code: true, text: command.line, copied: command.copied),
          const SizedBox(height: 2),
        ],
      ],
    );
  }
}

/// The one button of a letter.
class _Only extends StatelessWidget {
  const _Only(this.button);
  final Widget button;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 16),
    child: Answers(children: [button]),
  );
}

class _TryAgain extends StatelessWidget {
  const _TryAgain({this.left = 0});

  /// In seconds, until it does something. It is one button all the time, so that it keeps the focus.
  final int left;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final waits = left > 0;
    final client = ClientScope.of(context).client;
    return _Only(
      Press(
        onPress: waits ? () {} : client.tryAgain,
        dim: waits,
        radius: AnswerFace.radius,
        child: AnswerFace(
          strong: !waits,
          child: Text(
            waits ? t.entry.tryAgainIn(minutesLeft(left)) : t.entry.tryAgain,
            // A number that counts keeps its place.
            style: AnswerFace.text.copyWith(
              color: waits ? talk.answerText : talk.strongText,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
            textAlign: TextAlign.center,
          ),
        ),
      ),
    );
  }
}

/// The same, once the pause of the service is over. Until then it says how long is left.
class _AfterPause extends StatefulWidget {
  const _AfterPause();

  @override
  State<_AfterPause> createState() => _AfterPauseState();
}

class _AfterPauseState extends State<_AfterPause> {
  late final int _until;

  @override
  void initState() {
    super.initState();
    _until = ClientScope.of(context).client.clock() + _pause.inMilliseconds;
  }

  @override
  Widget build(BuildContext context) => CountDown(
    until: _until,
    builder: (context, left) => _TryAgain(left: left!.seconds),
  );
}

/// The device was in when it opened a link, which it did not use.
class AlreadyIn extends StatelessWidget {
  const AlreadyIn({super.key});

  @override
  Widget build(BuildContext context) {
    final words = t.entry.alreadyIn;
    return PaperCard(
      focused: true,
      icon: Pic.check,
      head: words.head,
      says: words.says,
      children: [_Only(AnswerButton(words.goOn, strong: true, onPress: ClientScope.of(context).client.goOn))],
    );
  }
}

/// The device may be in: nothing answers it.
class NoContact extends StatelessWidget {
  const NoContact({super.key});

  @override
  Widget build(BuildContext context) {
    final words = t.entry.noContact;
    return PaperCard(
      focused: true,
      icon: Pic.network,
      head: words.head,
      aside: Row(mainAxisSize: MainAxisSize.min, spacing: 7, children: [const Dots.small(), Text(words.trying)]),
      says: words.says,
      children: [
        const SizedBox(height: 8),
        Text(words.hint),
        _Only(AnswerButton(words.tryNow, strong: true, onPress: ClientScope.of(context).client.tryAgain)),
      ],
    );
  }
}
