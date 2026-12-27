import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/display.dart';
import '../../store/select.dart';
import '../../ui/toast.dart';
import '../../words/sentences.dart';
import '../../words/tasks_pt_br.dart';

/// Says what came of a cancelling: the strip goes with the task, and the owner may have left its page. While the task
/// goes on, what did not work stays for the button that was pressed.
class TaskWatch extends StatefulWidget {
  const TaskWatch({required this.child, super.key});
  final Widget child;

  @override
  State<TaskWatch> createState() => _TaskWatchState();
}

class _TaskWatchState extends State<TaskWatch> {
  late final Shown _shown = ClientScope.of(context);
  late final Toaster _toaster = Toaster.of(context);
  HeldTasks? _heard;

  @override
  void initState() {
    super.initState();
    _shown.addListener(_look);
  }

  @override
  void dispose() {
    _shown.removeListener(_look);
    super.dispose();
  }

  void _look() {
    final tasks = _shown.client.state.tasks;
    if (identical(tasks, _heard)) return;
    _heard = tasks;
    for (final MapEntry(key: id, value: status) in tasks.cancels.entries) {
      final task = tasks[id];
      if (task != null && isTaskOpen(task)) continue;
      final says = switch (status) {
        Accepted() => taskWords.wasCancelled,
        // One that ended by itself meanwhile is no problem: what it came to is said where it stood.
        Failed(:final reason) => task == null ? taskWords.notCancelled(whyNot(reason)) : null,
        _ => null,
      };
      if (isInAir(status)) continue;
      if (says != null) _toaster.say(says);
      // The state is on its way to whoever listens: a command waits for it to be there.
      scheduleMicrotask(() => _shown.client.heardCancel(id));
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
