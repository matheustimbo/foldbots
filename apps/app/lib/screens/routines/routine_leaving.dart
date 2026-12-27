import 'dart:ui' show SemanticsRole;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../theme/theme.dart';
import '../../ui/page_buttons.dart';
import '../../ui/still.dart';
import '../../words/routines_pt_br.dart';

/// Whether to lose what the owner wrote of a routine. On a phone it is at the foot of the window, and elsewhere in the
/// middle, as the question about the changes of a bot.
class RoutineLeaving extends StatefulWidget {
  const RoutineLeaving({required this.isNew, required this.onLeave, required this.onStay, super.key});
  final bool isNew;
  final VoidCallback onLeave;
  final VoidCallback onStay;

  @override
  State<RoutineLeaving> createState() => _RoutineLeavingState();
}

class _RoutineLeavingState extends State<RoutineLeaving> {
  final _scope = FocusScopeNode(debugLabel: 'the question about the routine');

  /// At most, in a window with more.
  static const _wide = 440.0;

  @override
  void dispose() {
    _scope.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event.logicalKey != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
    if (event is KeyDownEvent) widget.onStay();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    const w = routineWords;
    final color = context.fold.color;
    final title = widget.isNew ? w.leaveNew : w.leaveEdit;
    final sheet = Semantics(
      container: true,
      explicitChildNodes: true,
      scopesRoute: true,
      namesRoute: true,
      role: SemanticsRole.dialog,
      label: title,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: color.sheet,
          borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetCorner)),
          border: Border.all(color: color.edge),
          boxShadow: const [BoxShadow(color: Color(0x33000000), offset: Offset(0, 12), blurRadius: 40)],
        ),
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(17, 20, 17, 12),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4),
                child: Semantics(header: true, child: Text(title, style: TextStyles.title)),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 6, 4, 16),
                child: Text(w.leaveSays, style: TextStyles.body.copyWith(color: context.talk.support)),
              ),
              MainButton(w.stay, onPress: widget.onStay),
              const SizedBox(height: 6),
              // A press that began before the question was there does not count.
              StillPress(
                about: title,
                onPress: widget.onLeave,
                radius: MainFace.radius,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minHeight: Sizes.action),
                  child: Center(
                    heightFactor: 1,
                    child: Text(
                      w.leave,
                      textAlign: TextAlign.center,
                      style: TextStyles.strong.copyWith(color: color.stoppedTalk),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    final isPhone = !context.shellWidth.beside;
    return BlockSemantics(
      child: Closes(
        onClose: widget.onStay,
        child: FocusScope(
          node: _scope,
          autofocus: true,
          onKeyEvent: _key,
          child: TweenAnimationBuilder(
            tween: Tween<double>(begin: 0, end: 1),
            duration: Motion.of(context, Motion.menu),
            curve: Motion.menuCurve,
            builder: (context, way, sheet) => Stack(
              fit: StackFit.expand,
              children: [
                GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  excludeFromSemantics: true,
                  onTap: widget.onStay,
                  child: Opacity(
                    opacity: way,
                    child: ColoredBox(color: color.veil),
                  ),
                ),
                SafeArea(
                  minimum: const EdgeInsets.all(10),
                  child: Align(
                    alignment: isPhone ? Alignment.bottomCenter : Alignment.center,
                    child: Opacity(
                      opacity: way,
                      child: Transform.translate(offset: Offset(0, (1 - way) * (isPhone ? 60 : 12)), child: sheet),
                    ),
                  ),
                ),
              ],
            ),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: _wide),
              child: sheet,
            ),
          ),
        ),
      ),
    );
  }
}
