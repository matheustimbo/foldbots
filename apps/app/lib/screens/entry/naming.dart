import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import 'dots_of.dart';
import 'name_field.dart';

/// Asks what this device is called, and says that it is entering.
class Naming extends StatefulWidget {
  const Naming({required this.name, required this.entering, super.key});

  /// What it would call itself.
  final String name;
  final bool entering;

  @override
  State<Naming> createState() => _NamingState();
}

class _NamingState extends State<Naming> {
  late final _text = TextEditingController(text: widget.name);
  final _focus = FocusNode(debugLabel: 'the name of this device');
  bool _missing = false;

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _enter() {
    if (widget.entering) return;
    final entered = ClientScope.of(context).client.enter(_text.text);
    setState(() => _missing = !entered);
    if (!entered) _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final naming = t.entry.naming;
    final entering = widget.entering;
    return PaperCard(
      focused: true,
      icon: Pic.letter,
      head: naming.head,
      says: naming.says,
      children: [
        const SizedBox(height: 8),
        // The field says it aloud.
        ExcludeSemantics(child: Text(naming.hint)),
        const SizedBox(height: 16),
        NameField(
          text: _text,
          focus: _focus,
          label: naming.field,
          hint: _missing ? naming.missing : naming.hint,
          most: deviceNameMax,
          isWrong: _missing,
          readOnly: entering,
          onSubmit: _enter,
        ),
        if (_missing) ...[const SizedBox(height: 9), Trouble(naming.missing, live: false)],
        const SizedBox(height: 12),
        Press(
          onPress: _enter,
          dim: entering,
          color: talk.strong,
          radius: const BorderRadius.all(Radius.circular(12)),
          focusOutside: true,
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 50),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                spacing: 10,
                children: [
                  if (entering) DotsOf(color: talk.strongText),
                  Flexible(
                    child: Text(
                      entering ? naming.entering : naming.enter,
                      style: TextStyles.strong.copyWith(color: talk.strongText),
                      textAlign: TextAlign.center,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}
