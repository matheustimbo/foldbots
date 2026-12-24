import 'package:flutter/services.dart' show TextInputAction;
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/line_field.dart';
import '../../ui/page_buttons.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import 'described.dart';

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
  late String _name = widget.name;
  final _focus = FocusNode(debugLabel: 'the name of this device');
  bool _missing = false;

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  void _enter() {
    final client = ClientScope.of(context).client;
    // Asked of the client: a second press can come before this is built again.
    if (client.state.entry is! EntryNaming) return;
    final entered = client.enter(_name);
    setState(() => _missing = !entered);
    if (!entered) _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final naming = t.entry.naming;
    final entering = widget.entering;
    return PaperCard(
      focused: true,
      icon: Pic.letter,
      head: naming.head,
      says: naming.says,
      children: [
        const SizedBox(height: 8),
        Text(naming.hint),
        const SizedBox(height: 16),
        Described(
          by: _missing ? null : naming.hint,
          child: LineField(
            value: _name,
            onChanged: (name) => setState(() => _name = name),
            onEnter: _enter,
            aloud: naming.field,
            max: deviceNameMax,
            wrong: _missing ? naming.missing : null,
            // The focus goes to the field, which says it.
            wrongLive: false,
            fixed: entering,
            focusNode: _focus,
            color: context.talk.background,
            action: TextInputAction.go,
          ),
        ),
        const SizedBox(height: 12),
        // It keeps its colour while it enters, which a `MainButton` does not.
        Press(
          onPress: _enter,
          dim: entering,
          radius: MainFace.radius,
          focusOutside: true,
          child: MainFace(
            entering ? naming.entering : naming.enter,
            before: entering ? Dots(color: context.talk.strongText) : null,
          ),
        ),
      ],
    );
  }
}
