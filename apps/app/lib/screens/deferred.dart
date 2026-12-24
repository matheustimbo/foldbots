import 'dart:async';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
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

/// What a [Part] builds, once it is in. When it is in already, that is in the same frame.
class Deferred extends StatefulWidget {
  const Deferred(this.part, this.child, {this.meanwhile = const _Page(), super.key});
  final Part part;
  final Widget Function() child;

  /// Until it is there.
  final Widget meanwhile;

  @override
  State<Deferred> createState() => _DeferredState();
}

class _DeferredState extends State<Deferred> {
  static const _again = Duration(seconds: 3);
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    unawaited(_fetch(widget.part));
  }

  /// Another part may take the place of this one, as the letters of the door do.
  @override
  void didUpdateWidget(Deferred old) {
    super.didUpdateWidget(old);
    if (old.part == widget.part) return;
    _failed = false;
    unawaited(_fetch(widget.part));
  }

  Future<void> _fetch(Part part) async {
    if (part.isIn) return;
    bool isWanted() => mounted && widget.part == part;
    while (isWanted() && !part.isIn) {
      try {
        await part.fetch();
      } on Object {
        if (isWanted()) setState(() => _failed = true);
        await Future<void>.delayed(_again);
      }
    }
    if (isWanted()) setState(() {});
  }

  @override
  Widget build(BuildContext context) => widget.part.isIn
      ? widget.child()
      : _failed
      ? Center(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Text(t.app.reconnecting, textAlign: TextAlign.center),
          ),
        )
      : widget.meanwhile;
}

/// The ground of a page.
class _Page extends StatelessWidget {
  const _Page();

  @override
  Widget build(BuildContext context) => ColoredBox(color: context.talk.background, child: const SizedBox.expand());
}
