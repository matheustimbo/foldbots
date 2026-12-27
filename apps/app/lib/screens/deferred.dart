import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../store/memory.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../ui/notice.dart';
import '../words/words.dart';

/// A part of the build that the web fetches apart from the first load, given the `loadLibrary` of its import. Elsewhere
/// it is in the program already.
final class Part {
  Part(this._load);
  final Future<void> Function() _load;
  Future<void>? _coming;

  /// It is in, and what it has can be built.
  bool get isIn => _isIn;
  bool _isIn = false;

  /// Fails when there is no connection, or when the part is gone with the build it was of. Then it can be asked again.
  Future<void> fetch() => _coming ??= _fetch();

  Future<void> _fetch() async {
    try {
      await _load();
      _isIn = true;
    } finally {
      if (!_isIn) _coming = null;
    }
  }

  /// What is wanted soon is in when it is asked for. Without it, it is asked for then.
  static void prefetch(List<Part> parts) {
    for (final part in parts) {
      part.fetch().ignore();
    }
  }
}

/// The parts that the pages on screen wait for, and that the service does not give though it is there: they went with the
/// build they were of. Another version runs, and the page has to be loaded again.
final class GoneParts extends ChangeNotifier {
  final _parts = <Part>{};
  bool get isEmpty => _parts.isEmpty;

  /// The page was loaded again for this, and it did not help. The owner says when to do it again.
  bool get stays => _stays;
  bool _stays = false;
  set stays(bool stays) {
    if (stays == _stays) return;
    _stays = stays;
    notifyListeners();
  }

  void add(Part part) {
    if (_parts.add(part)) notifyListeners();
  }

  void remove(Part part) {
    if (_parts.remove(part)) notifyListeners();
  }

  /// Null at the door.
  static GoneParts? maybeOf(BuildContext context) => PageMemory.maybeOf(context)?.one(GoneParts.new);
}

/// What a [Part] builds, once it is in. When it is in already, that is in the same frame.
class Deferred extends StatefulWidget {
  const Deferred(this.part, this.child, {this.meanwhile = const _Page(), this.frame, super.key});
  final Part part;
  final Widget Function() child;

  /// Until it is there.
  final Widget meanwhile;

  /// Around [meanwhile] and what says why the part has not arrived yet.
  final Widget Function(BuildContext context, Widget child)? frame;

  @override
  State<Deferred> createState() => _DeferredState();
}

class _DeferredState extends State<Deferred> {
  static const _again = Duration(seconds: 3);

  /// Of this many in a row with a connection, the part is gone. One may be the network, before the client hears of it.
  static const _isGone = 2;
  bool _failed = false;
  int _failures = 0;
  late final GoneParts? _gone;

  @override
  void initState() {
    super.initState();
    _gone = GoneParts.maybeOf(context);
    unawaited(_fetch(widget.part));
  }

  /// Another part may take the place of this one, as the letters of the door do.
  @override
  void didUpdateWidget(Deferred old) {
    super.didUpdateWidget(old);
    if (old.part == widget.part) return;
    _noLonger(old.part);
    _failed = false;
    unawaited(_fetch(widget.part));
  }

  @override
  void dispose() {
    _noLonger(widget.part);
    super.dispose();
  }

  /// Nobody waits for [part] here now. Told after the frame: what hears of it may be in the one being built.
  void _noLonger(Part part) {
    _failures = 0;
    final gone = _gone;
    if (gone == null || gone.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback((_) => gone.remove(part));
  }

  Future<void> _fetch(Part part) async {
    if (part.isIn) return;
    bool isWanted() => mounted && widget.part == part;
    while (isWanted() && !part.isIn) {
      try {
        await part.fetch();
      } on Object {
        if (mounted && widget.part == part) {
          setState(() => _failed = true);
          final isLive = ClientScope.of(context).state.status == ConnectionStatus.live;
          _failures = isLive ? _failures + 1 : 0;
          if (_failures >= _isGone) _gone?.add(part);
        }
        await Future<void>.delayed(_again);
      }
    }
    if (!isWanted()) return;
    _noLonger(part);
    setState(() {});
  }

  Widget _waiting(BuildContext context, Widget child) => switch (widget.frame) {
    null => child,
    final frame => frame(context, child),
  };

  @override
  Widget build(BuildContext context) {
    if (widget.part.isIn) return widget.child();
    if (!_failed) return _waiting(context, widget.meanwhile);
    final gone = _gone;
    if (gone == null) return _waiting(context, _Says(Text(t.app.reconnecting, textAlign: TextAlign.center)));
    // With a connection it is no lost one: the page is loaded again for it. While the version changes, the band says why.
    return ListenableBuilder(
      listenable: gone,
      builder: (context, _) => Select(
        (state) => (isToTellOfConnection(state), state.status == ConnectionStatus.live),
        builder: (context, connection, _) => _waiting(context, switch (connection) {
          (true, _) => _Says(Text(t.app.reconnecting, textAlign: TextAlign.center)),
          (_, true) when gone.stays => const _Says(Outdated()),
          _ => widget.meanwhile,
        }),
      ),
    );
  }
}

/// In the place of a part, why it is not there.
class _Says extends StatelessWidget {
  const _Says(this.child);
  final Widget child;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(padding: const EdgeInsets.all(16), child: child),
  );
}

/// The ground of a page.
class _Page extends StatelessWidget {
  const _Page();

  @override
  Widget build(BuildContext context) => ColoredBox(color: context.talk.background, child: const SizedBox.expand());
}
