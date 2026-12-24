import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../ui/still.dart';
import '../../ui/toast.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../devices/facts.dart';
import 'open_link.dart';

/// The link for another device: `AddDevice.tsx`. It is made where the owner asks for it, and this page shows it.
/// `LinkWatch` leaves it when the owner goes elsewhere.
class AddDeviceScreen extends StatefulWidget {
  const AddDeviceScreen({super.key});

  @override
  State<AddDeviceScreen> createState() => _AddDeviceScreenState();
}

class _AddDeviceScreenState extends State<AddDeviceScreen> {
  late final AppRouter _router = RouterScope.of(context);
  Shown? _shown;

  /// The page goes back by itself, and does so once: a browser takes a moment to go back.
  bool _isLeaving = false;

  bool get _isHere => _router.value == FixedRoute.addDevice;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown = ClientScope.of(context);
    if (identical(shown, _shown)) return;
    _shown?.removeListener(_changed);
    _shown = shown..addListener(_changed);
    _changed();
  }

  @override
  void dispose() {
    _shown?.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (_isLeaving || !_isHere) return;
    switch (_shown!.state.link) {
      // The app was opened here, or the owner went back to it: a link is made only when they ask.
      case null:
        _leave(null);
      case LinkEnded(ending: LinkOver.cancelledHere):
        _leave(t.link.ended);
      default:
    }
  }

  void _leave(String? says) {
    _isLeaving = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (_isHere) _back();
      if (says != null) Toaster.of(context).say(says);
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// To the devices, with [open] open.
  void _back([ClientId? open]) {
    OpenDevice.of(context).value = open;
    _router.up();
  }

  @override
  Widget build(BuildContext context) => PageFrame(
    title: t.link.title,
    back: t.link.back,
    onBack: _back,
    child: Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
      child: Select(
        (state) => state.link,
        builder: (context, link, _) => switch (link) {
          null => const SizedBox.shrink(),
          LinkMaking() => PaperCard(
            icon: Pic.link,
            head: t.link.head,
            says: t.link.making,
            children: const [
              SizedBox(height: 8),
              Align(alignment: AlignmentDirectional.centerStart, child: Dots()),
            ],
          ),
          LinkOpen(:final linkId) => OpenLink(link, key: ValueKey(linkId)),
          // The page goes back from here at once.
          LinkEnded(ending: LinkOver.cancelledHere) => PaperCard(icon: Pic.link, head: t.link.head, says: t.link.ended),
          LinkEnded(ending: LinkUsed(:final clientId, :final again)) => _UsedLink(
            clientId,
            again: again,
            onBack: _back,
          ),
          LinkEnded(ending: final LinkOver ending, :final at) => _OverLink(ending, at: at, onBack: _back),
          LinkFailed(:final reason) => _FailedLink(reason, onBack: _back),
        },
      ),
    ),
  );
}

class _UsedLink extends StatelessWidget {
  const _UsedLink(this.clientId, {required this.again, required this.onBack});
  final ClientId clientId;
  final bool again;
  final void Function([ClientId? open]) onBack;

  @override
  Widget build(BuildContext context) => Select(
    (state) => factsOf(state)[clientId]?.name,
    builder: (context, name, _) {
      final words = t.link.used;
      final said = name == null ? words.someone : isolate(name);
      Widget answer(String says, VoidCallback onPress) => StillPress(
        about: '${clientId.value} $name',
        onPress: onPress,
        radius: AnswerFace.radius,
        child: AnswerFace(
          child: Text(says, style: AnswerFace.text, textAlign: TextAlign.center),
        ),
      );
      return PaperCard(
        key: const ValueKey('used'),
        icon: Pic.check,
        head: words.head,
        aside: Text(words.now),
        says: again ? words.saysAgain(said) : words.says(said),
        brief: true,
        focused: true,
        children: [
          const SizedBox(height: 8),
          Text(words.hint),
          const SizedBox(height: 16),
          Answers(
            children: [
              answer(t.newcomer.mine, () {
                ClientScope.of(context).client.noticeDevice(clientId);
                onBack();
              }),
              answer(t.newcomer.notMine, () => onBack(clientId)),
            ],
          ),
        ],
      );
    },
  );
}

/// A link that is over with nobody in by it, as far as the service said.
class _OverLink extends StatelessWidget {
  const _OverLink(this.ending, {required this.at, required this.onBack});
  final LinkOver ending;
  final Timestamp? at;
  final void Function([ClientId? open]) onBack;

  @override
  Widget build(BuildContext context) {
    final (icon, head, says, hint) = switch (ending) {
      LinkOver.expired => (Pic.clock, t.link.expired.head, t.link.expired.says, t.link.expired.nobody),
      LinkOver.timeOver => (Pic.clock, t.link.expired.head, t.link.expired.says, t.link.expired.hint),
      LinkOver.replaced => (Pic.link, t.link.replaced.head, t.link.replaced.says, t.link.replaced.hint),
      LinkOver.cancelled ||
      LinkOver.cancelledHere ||
      LinkOver.over => (Pic.link, t.link.over.head, t.link.over.says, t.link.over.hint),
    };
    final isReplaced = ending == LinkOver.replaced;
    final isExpired = ending == LinkOver.expired || ending == LinkOver.timeOver;
    return _Told(
      key: const ValueKey('over'),
      icon: icon,
      head: head,
      aside: isReplaced && at != null ? Text(clockTime(at!)) : null,
      says: says,
      hint: hint,
      answers: [
        AnswerButton(t.link.another, strong: isExpired, onPress: () => _askAgain(context)),
        if (!isExpired) AnswerButton(isReplaced ? t.link.leave : t.link.seeDevices, onPress: onBack),
      ],
    );
  }
}

/// A press may end after the owner left and before the page is gone: that one asks for nothing, for the link would open
/// with nobody to see it.
void _askAgain(BuildContext context) {
  if (RouterScope.of(context).value == FixedRoute.addDevice) ClientScope.of(context).client.askForLink();
}

class _FailedLink extends StatelessWidget {
  const _FailedLink(this.reason, {required this.onBack});
  final Reason reason;
  final void Function([ClientId? open]) onBack;

  @override
  Widget build(BuildContext context) {
    if (reason == const Rejected(CommandRejectionKnown.tooManyDevices)) {
      return _Told(
        key: const ValueKey('full'),
        icon: Pic.stop,
        head: t.link.full.head,
        says: t.link.full.says,
        hint: t.link.full.hint,
        answers: [AnswerButton(t.link.seeDevices, strong: true, onPress: onBack)],
      );
    }
    final isSilent = reason == Unheard.noAnswer;
    return _Told(
      key: const ValueKey('failed'),
      icon: isSilent ? Pic.network : Pic.stop,
      head: isSilent ? t.link.failed.head : t.link.failed.refused,
      says: t.link.failed.says,
      hint: isSilent ? t.link.failed.hint : whyNot(reason),
      answers: [AnswerButton(t.link.tryAgain, strong: true, onPress: () => _askAgain(context))],
    );
  }
}

/// What came of a link, and what to do now.
class _Told extends StatelessWidget {
  const _Told({
    required this.icon,
    required this.head,
    required this.says,
    required this.hint,
    required this.answers,
    this.aside,
    super.key,
  });
  final Pic icon;
  final String head;
  final Widget? aside;
  final String says;
  final String hint;
  final List<Widget> answers;

  @override
  Widget build(BuildContext context) => PaperCard(
    icon: icon,
    head: head,
    aside: aside,
    says: says,
    focused: true,
    children: [
      const SizedBox(height: 8),
      Text(hint),
      const SizedBox(height: 16),
      Answers(children: answers),
    ],
  );
}
