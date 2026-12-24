import 'dart:async';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../words/words.dart';

/// A screen that is rarely opened, in a part of the build that the web fetches when it is first asked
/// for. Once it is in, it opens in the same frame.
class Deferred extends StatefulWidget {
  const Deferred(this.load, this.screen, {super.key});

  /// The `loadLibrary` of its import.
  final Future<void> Function() load;
  final Widget Function() screen;

  @override
  State<Deferred> createState() => _DeferredState();
}

final _loaded = <Future<void> Function()>{};

class _DeferredState extends State<Deferred> {
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    if (!_loaded.contains(widget.load)) unawaited(_load());
  }

  Future<void> _load() async {
    try {
      await widget.load();
      _loaded.add(widget.load);
    } on Object {
      // The part is gone with the build it was of, or there is no connection now.
      _failed = true;
    }
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    if (_loaded.contains(widget.load)) return widget.screen();
    final talk = context.fold.talk(BotPaint.channel);
    return ColoredBox(
      color: talk.background,
      child: !_failed
          ? const SizedBox.expand()
          : Center(
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Text(t.app.reconnecting, textAlign: TextAlign.center),
              ),
            ),
    );
  }
}
