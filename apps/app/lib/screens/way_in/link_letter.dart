import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/service_native.dart';
import '../../theme/theme.dart';
import '../../ui/answer.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/line_field.dart';
import '../../ui/toast.dart';
import '../../words/native_pt_br.dart';

/// Takes the link that lets this device in, pasted or typed. It says where the link leads before anything is asked there,
/// and only the owner's press goes on: a link may come from anyone, and whoever made it chose the address.
class LinkLetter extends StatefulWidget {
  const LinkLetter({required this.onUse, required this.typed, super.key});
  final void Function(PairingLink link) onUse;
  final TypedLink typed;

  @override
  State<LinkLetter> createState() => _LinkLetterState();
}

class _LinkLetterState extends State<LinkLetter> {
  final _focus = FocusNode(debugLabel: 'the link to come in by');
  final _answers = GlobalKey();
  late String _text = widget.typed.text;

  /// The owner went on with what is no link.
  bool _wrong = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Asked for so that this runs again as the keyboard comes.
    MediaQuery.viewInsetsOf(context);
    _bringAddress();
  }

  /// The keyboard of a phone has a key that goes on, and it must not cover where the link leads.
  void _bringAddress() {
    if (readPairingLink(_text) == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final answers = _answers.currentContext;
      if (answers == null || !answers.mounted) return;
      unawaited(Scrollable.ensureVisible(answers, alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd));
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  void _write(String text) {
    widget.typed.text = text;
    setState(() {
      _text = text;
      _wrong = false;
    });
    _bringAddress();
  }

  Future<void> _paste() async {
    final toaster = Toaster.of(context);
    String? text;
    try {
      text = (await Clipboard.getData(Clipboard.kTextPlain))?.text?.trim();
    } on PlatformException {
      // The owner did not let the app read it.
    }
    if (!mounted) return;
    if (text == null || text.isEmpty) return toaster.say(nativeWords.nothingToPaste);
    _write(text);
    if (readPairingLink(text) == null) setState(() => _wrong = true);
  }

  void _goOn() {
    final link = readPairingLink(_text);
    if (link != null) {
      widget.typed.text = '';
      return widget.onUse(link);
    }
    setState(() => _wrong = true);
    _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final link = readPairingLink(_text);
    return PaperCard(
      icon: Pic.link,
      head: nativeWords.link,
      says: nativeWords.paste,
      children: [
        const SizedBox(height: 16),
        LineField(
          value: _text,
          onChanged: _write,
          onEnter: _goOn,
          aloud: nativeWords.link,
          wrong: _wrong ? nativeWords.notALink : null,
          focusNode: _focus,
          color: context.talk.background,
          action: TextInputAction.go,
          capitals: false,
          corrects: false,
        ),
        if (link != null) _Address(link.service),
        const SizedBox(height: 16),
        Answers(
          key: _answers,
          children: [
            AnswerButton(nativeWords.pasteButton, strong: link == null, onPress: _paste),
            AnswerButton(nativeWords.goOn, strong: link != null, onPress: _goOn),
          ],
        ),
      ],
    );
  }
}

/// Where the link leads, whole: an address that is cut hides who it is of.
class _Address extends StatelessWidget {
  const _Address(this.service);
  final Uri service;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: true,
    child: Padding(
      padding: const EdgeInsets.only(top: 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(nativeWords.leadsTo),
          Text(
            service.hasPort ? '${service.host}:${service.port}' : service.host,
            style: TextStyles.strong,
            textDirection: TextDirection.ltr,
          ),
          const SizedBox(height: 6),
          Text(nativeWords.onlyYours, style: TextStyles.hint.copyWith(color: context.talk.support)),
        ],
      ),
    ),
  );
}
