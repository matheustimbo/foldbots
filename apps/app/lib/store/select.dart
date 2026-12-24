import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'display.dart';

/// Gives the client to what is under it, with the names in its state made safe to show.
class ClientScope extends InheritedWidget {
  ClientScope({required FoldClient client, required super.child, super.key}) : shown = Shown(client);
  final Shown shown;

  /// For a command, or for what happens outside a build. It does not subscribe: a build reads with
  /// [Select].
  static Shown of(BuildContext context) => context.getInheritedWidgetOfExactType<ClientScope>()!.shown;

  @override
  bool updateShouldNotify(ClientScope old) => old.shown.client != shown.client;
}

/// Rebuilds when what [pick] takes from the state changes, and for nothing else.
///
/// [pick] runs at every event, so it looks something up and builds nothing: `(state) => state.status`,
/// `(state) => botById(state, botId)`. What takes work is kept by a function that remembers its last
/// answer, as `groupsOf` does. Two values are the same when they are equal; for a list or a record of
/// lists made anew each time, say when with [same].
class Select<T> extends StatefulWidget {
  const Select(this.pick, {required this.builder, this.same, this.child, super.key});

  final T Function(ClientState state) pick;
  final bool Function(T before, T now)? same;
  final ValueWidgetBuilder<T> builder;

  /// What of it does not depend on the value: it is not rebuilt.
  final Widget? child;

  @override
  State<Select<T>> createState() => _SelectState<T>();
}

class _SelectState<T> extends State<Select<T>> {
  Shown? _client;
  late T _value;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final client = context.dependOnInheritedWidgetOfExactType<ClientScope>()!.shown;
    if (identical(client, _client)) return;
    _client?.removeListener(_changed);
    _client = client..addListener(_changed);
    _value = widget.pick(client.state);
  }

  @override
  void didUpdateWidget(Select<T> old) {
    super.didUpdateWidget(old);
    // The new pick may be of another conversation.
    _value = _kept(widget.pick(_client!.state));
  }

  @override
  void dispose() {
    _client?.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final now = _kept(widget.pick(_client!.state));
    if (identical(now, _value)) return;
    setState(() => _value = now);
  }

  /// The value there was when [now] is the same, so that what is under it compares by identity too.
  T _kept(T now) => (widget.same ?? _equal)(_value, now) ? _value : now;

  static bool _equal(Object? a, Object? b) => a == b;

  @override
  Widget build(BuildContext context) => widget.builder(context, _value, widget.child);
}
