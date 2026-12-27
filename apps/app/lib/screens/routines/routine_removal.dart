import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../words/routines_pt_br.dart';
import '../../words/words.dart';
import 'routine_facts.dart';

/// Removes a routine, which does not come back: the first press asks, in its own place, and says what stays.
class RoutineRemoval extends StatefulWidget {
  const RoutineRemoval(this.routine, {required this.isBusy, super.key});
  final Routine routine;

  /// It is being removed.
  final bool isBusy;

  @override
  State<RoutineRemoval> createState() => _RoutineRemovalState();
}

class _RoutineRemovalState extends State<RoutineRemoval> {
  final _asking = Asking.standing();
  final _acts = GlobalKey();

  @override
  void initState() {
    super.initState();
    _asking.addListener(_changed);
  }

  void _changed() => setState(() {});

  @override
  void dispose() {
    _asking.dispose();
    super.dispose();
  }

  void _asked() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) _acts.currentContext?.findRenderObject()?.showOnScreen();
  });

  static const _radius = BorderRadius.all(Radius.circular(Sizes.answerRadius));

  static Widget _face(String says, {required Color color, Color? ring}) => DecoratedBox(
    decoration: BoxDecoration(
      borderRadius: _radius,
      border: ring == null ? null : Border.all(color: ring, width: 2),
    ),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.touch),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: Text(
            says,
            textAlign: TextAlign.center,
            style: TextStyles.choice.copyWith(color: color, fontWeight: FontWeight.w600),
          ),
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    const w = routineWords;
    final routine = widget.routine;
    final name = calledRoutine(routine.plan.name);
    // One that only waits goes with the routine.
    final hasBegun = openRunOf(routine)?.progress is RunWork;
    // Another name, or a run that ended while the owner reads it, asks anew.
    _asking.about(widget.isBusy ? null : '${routine.routineId.value}\n$name\n$hasBegun');
    final asks = _asking.isAsking;
    final color = context.fold.color;
    final stopped = color.stoppedTalk;
    final hint = TextStyles.choice.copyWith(color: context.talk.support, fontWeight: FontWeight.w400);
    final act = Column(
      key: _acts,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (asks) ...[
          Semantics(
            container: true,
            liveRegion: true,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(w.asksRemove(name), style: TextStyles.answered.copyWith(color: color.text)),
                const SizedBox(height: 5),
                Text(hasBegun ? '${w.removeSays} ${w.removeRunning}' : w.removeSays, style: hint),
              ],
            ),
          ),
          const SizedBox(height: 13),
        ],
        if (widget.isBusy)
          Semantics(container: true, liveRegion: true, child: _face(w.removing, color: context.talk.support))
        else
          AskPress(
            asking: _asking,
            onAsk: _asked,
            onConfirm: () => ClientScope.of(context).client.removeRoutine(routine.routineId),
            color: asks ? null : const Color(0x00000000),
            hoverColor: color.wash,
            radius: _radius,
            child: _face(w.remove, color: stopped, ring: asks ? stopped : null),
          ),
        if (asks)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Press(
              onPress: _asking.cancel,
              radius: _radius,
              hoverColor: color.wash,
              child: _face(w.keep, color: color.text),
            ),
          ),
        Aloud(
          asks
              ? w.removeAgain
              : _asking.wasWithdrawn
              ? t.confirm.withdrawn
              : null,
        ),
      ],
    );
    return asks
        ? WashBox(
            child: Padding(padding: const EdgeInsets.all(15), child: act),
          )
        : Center(heightFactor: 1, child: IntrinsicWidth(child: act));
  }
}
