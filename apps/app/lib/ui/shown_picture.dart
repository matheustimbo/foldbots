import 'dart:async';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/router.dart';
import '../store/select.dart';
import '../text/names.dart';
import '../theme/theme.dart';
import '../words/words.dart';
import 'icon.dart';
import 'press.dart';
import 'round_button.dart';
import 'said.dart';

// The pictures of a conversation. Their bytes come from the service and not from an address, and are decoded no larger
// than they are drawn. One that moves does so only when it is open. What a bot shows is not trusted: whatever cannot be drawn says so in words, in its place.

/// The most room that one takes among the messages. It opens large.
const _wide = 420.0;
const _tall = 360.0;

/// The least, for a picture of a few pixels, or one that is a line: it can still be pressed.
const _least = Sizes.touch;

/// The longest side that is decoded for one that is open, in pixels of the screen. A zoom goes this far.
const _longest = 4096;

/// A picture that a bot shows, in the place of its [words], which are its name.
class ShownPicture extends StatelessWidget {
  const ShownPicture(this.file, {required this.words, super.key});
  final MessageFile file;
  final String words;

  @override
  Widget build(BuildContext context) => switch (file) {
    MessageFile(state: FileStateKnown.ready, :final picture?) => _Ready(
      key: ValueKey(file.fileId),
      id: file.fileId,
      size: Size(max(1, picture.width).toDouble(), max(1, picture.height).toDouble()),
      words: words,
    ),
    MessageFile(state: FileStateKnown.coming) => _Instead(words: words, says: t.conversation.picture.coming),
    MessageFile(state: FileStateKnown.missing, missing: final FileMissingKnown why) => _Instead(
      words: words,
      says: t.conversation.picture.missing(why),
      isLost: true,
    ),
    _ => _Instead(words: words, says: t.conversation.picture.missingUnknown, isLost: true),
  };
}

/// A picture of the owner's whose message is on its way. It opens once the message is there.
class SentPicture extends StatelessWidget {
  const SentPicture(this.bytes, {required this.words, super.key});

  /// Null when they are held no more.
  final Uint8List? bytes;
  final String words;

  @override
  Widget build(BuildContext context) => switch (bytes) {
    null => _Instead(words: words, says: t.conversation.sending),
    final bytes => ConstrainedBox(
      constraints: const BoxConstraints(minWidth: _least, minHeight: _least, maxWidth: _wide, maxHeight: _tall),
      child: ClipRRect(
        borderRadius: const BorderRadius.all(Radius.circular(Sizes.balloonRadius)),
        child: Semantics(
          image: true,
          label: words,
          child: Pixels(
            bytes,
            side: (_wide * MediaQuery.devicePixelRatioOf(context)).ceil(),
            instead: _Instead(words: words, says: t.conversation.picture.broken, isLost: true),
          ),
        ),
      ),
    ),
  };
}

/// In the place of a picture that is not there: its words, and why.
class _Instead extends StatelessWidget {
  const _Instead({required this.words, required this.says, this.isLost = false, this.onRetry});
  final String words;
  final String says;
  final bool isLost;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return SelectionContainer.disabled(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: _wide),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: talk.balloon,
            borderRadius: const BorderRadius.all(Radius.circular(Sizes.balloonRadius)),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                MergeSemantics(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      if (words.trim().isNotEmpty) Said(words, style: TextStyles.answered),
                      Text(
                        says,
                        style: TextStyles.note.copyWith(color: isLost ? context.fold.color.text : talk.support),
                      ),
                    ],
                  ),
                ),
                if (onRetry case final onRetry?)
                  Press(
                    onPress: onRetry,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(minHeight: Sizes.touch),
                      child: Align(
                        widthFactor: 1,
                        heightFactor: 1,
                        child: Text(
                          t.conversation.retry,
                          style: TextStyles.note.copyWith(decoration: TextDecoration.underline),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// One that the service has. Its room is there before its bytes, so that nothing moves as they come.
class _Ready extends StatefulWidget {
  const _Ready({required this.id, required this.size, required this.words, super.key});
  final FileId id;

  /// As the file says, before the turning that it may ask for.
  final Size size;
  final String words;

  @override
  State<_Ready> createState() => _ReadyState();
}

enum _Trouble { gone, notNow, broken }

class _ReadyState extends State<_Ready> {
  late FoldClient _client;
  Uint8List? _bytes;
  _Trouble? _trouble;
  final _focus = FocusNode(debugLabel: 'a picture in a message');
  OverlayEntry? _large;

  /// The file asks to be turned by a quarter, as a photo of a phone does.
  bool _isTurned = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _client = ClientScope.of(context).client;
    _bytes ??= _client.fileHere(widget.id);
    if (_bytes == null && _trouble == null) unawaited(_fetch());
  }

  @override
  void dispose() {
    _large?.remove();
    _large?.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _fetch() async {
    Uint8List? bytes;
    _Trouble? trouble;
    try {
      bytes = await _client.file(widget.id);
    } on FileTrouble catch (why) {
      trouble = why == FileTrouble.gone ? _Trouble.gone : _Trouble.notNow;
    }
    if (!mounted) return;
    setState(() {
      _bytes = bytes;
      _trouble = trouble;
    });
  }

  void _again() {
    setState(() => _trouble = null);
    unawaited(_fetch());
  }

  void _open() {
    final bytes = _bytes;
    if (bytes == null || _large != null) return;
    final paint = context.getInheritedWidgetOfExactType<TalkGround>()?.paint ?? BotPaint.channel;
    final entry = _large = OverlayEntry(
      builder: (_) => TalkGround(
        paint: paint,
        child: _Large(bytes: bytes, words: widget.words, onClose: _close),
      ),
    );
    Overlay.of(context).insert(entry);
  }

  void _close() {
    _large?.remove();
    _large?.dispose();
    _large = null;
    if (mounted) _focus.requestFocus();
  }

  void _drawn(Size size) {
    final isTurned = widget.size.width != widget.size.height && size.aspectRatio > 1 != widget.size.aspectRatio > 1;
    if (isTurned != _isTurned && size.width != size.height) setState(() => _isTurned = isTurned);
  }

  @override
  Widget build(BuildContext context) {
    if (_trouble case final trouble?) {
      return _Instead(
        words: widget.words,
        says: switch (trouble) {
          _Trouble.gone => t.conversation.picture.missing(FileMissingKnown.removed),
          _Trouble.notNow => t.conversation.picture.notHad,
          _Trouble.broken => t.conversation.picture.broken,
        },
        isLost: true,
        onRetry: trouble == _Trouble.notNow ? _again : null,
      );
    }
    final talk = context.talk;
    final size = _isTurned ? widget.size.flipped : widget.size;
    const round = BorderRadius.all(Radius.circular(Sizes.balloonRadius));
    return SelectionContainer.disabled(
      child: LayoutBuilder(
        builder: (context, room) {
          // Never larger than it is: a small one stays sharp.
          final fit = min(1.0, min(min(_wide, room.maxWidth) / size.width, _tall / size.height));
          final box = Size(max(_least, size.width * fit), max(_least, size.height * fit));
          final bytes = _bytes;
          final side = (box.longestSide * MediaQuery.devicePixelRatioOf(context)).ceil();
          return SizedBox.fromSize(
            size: Size(min(box.width, room.maxWidth), box.height),
            child: Press(
              onPress: _open,
              label: bytes == null ? '${widget.words}. ${t.conversation.picture.coming}' : widget.words,
              hint: bytes == null ? null : t.conversation.picture.open,
              dim: bytes == null,
              focusNode: _focus,
              radius: round,
              child: ClipRRect(
                borderRadius: round,
                child: ColoredBox(
                  color: talk.balloon,
                  child: bytes == null
                      ? Center(child: _Coming(widget.words))
                      : Pixels(
                          bytes,
                          side: min(side, _longest),
                          onDrawn: _drawn,
                          onBroken: () => setState(() => _trouble = _Trouble.broken),
                        ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}

/// The words of a picture whose bytes are on their way, as far as its room has place for them.
class _Coming extends StatelessWidget {
  const _Coming(this.words);
  final String words;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: Padding(
      padding: const EdgeInsets.all(8),
      child: Text(
        inFull(words),
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
        textAlign: TextAlign.center,
        style: TextStyles.note.copyWith(color: context.talk.support),
      ),
    ),
  );
}

/// The most that is decoded of one that moves, in pixels of all its frames together: some 500 of 800 x 600. The bytes of
/// a few MiB can hold frames for hours of work, and such a one stands still.
const _movingMost = 250000000;

/// The picture itself, decoded with no side longer than [side] pixels: its first frame, and the others when it [moves].
///
/// It is not Flutter's [Image]. That keeps what it draws in a cache of the whole app, which counts the pixels and not
/// the bytes that they came from: many small pictures of many bytes would stay there. Here all of it goes with the
/// widget, and only the client keeps the bytes, up to its own bound.
class Pixels extends StatefulWidget {
  const Pixels(
    this.bytes, {
    required this.side,
    this.fit = BoxFit.contain,
    this.moves = false,
    this.instead,
    this.onDrawn,
    this.onBroken,
    super.key,
  });
  final Uint8List bytes;
  final int side;
  final BoxFit fit;
  final bool moves;

  /// In its place when it cannot be drawn.
  final Widget? instead;
  final ValueChanged<Size>? onDrawn;
  final VoidCallback? onBroken;

  @override
  State<Pixels> createState() => _PixelsState();
}

class _PixelsState extends State<Pixels> {
  /// The size on screen may change by a pixel at a time, and each size is decoded anew: only a much larger one is worth it.
  late int _side = widget.side;
  ui.Image? _image;
  bool _isBroken = false;

  /// Of the reading that counts. Another one ends when it finds another here.
  Object? _reading;
  Timer? _next;
  Completer<void>? _due;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void didUpdateWidget(Pixels old) {
    super.didUpdateWidget(old);
    final isSame = identical(old.bytes, widget.bytes) && old.moves == widget.moves;
    if (isSame && widget.side <= _side * 1.5) return;
    _side = widget.side;
    unawaited(_read());
  }

  @override
  void dispose() {
    _stop();
    _image?.dispose();
    super.dispose();
  }

  /// The reading that waits goes on, to find that it is over and to let go of what it holds.
  void _stop() {
    _reading = null;
    _next?.cancel();
    if (_due case final due? when !due.isCompleted) due.complete();
  }

  Future<void> _read() async {
    _stop();
    final reading = _reading = Object();
    var pixels = 0;
    ui.TargetImageSize fit(int width, int height) {
      pixels = width * height;
      final scale = _side / max(width, height);
      if (scale >= 1) return const ui.TargetImageSize();
      return ui.TargetImageSize(width: max(1, (width * scale).round()), height: max(1, (height * scale).round()));
    }

    ui.Codec? codec;
    try {
      final buffer = await ui.ImmutableBuffer.fromUint8List(widget.bytes);
      codec = await ui.instantiateImageCodecWithSize(buffer, getTargetSize: fit);
      final count = codec.frameCount;
      final isMoving = widget.moves && count > 1 && count * pixels <= _movingMost;
      // Below zero for one without end.
      final rounds = codec.repetitionCount;
      for (var shown = 0; ; shown++) {
        final frame = await codec.getNextFrame();
        if (_reading != reading) return frame.image.dispose();
        _show(frame.image, isFirst: shown == 0);
        if (!isMoving || (rounds >= 0 && shown + 1 >= count * (rounds + 1))) return;
        await _after(frame.duration);
        if (_reading != reading) return;
      }
    } on Object {
      // The engine has no one kind of error for what it cannot decode.
      if (_reading == reading && _image == null) {
        setState(() => _isBroken = true);
        widget.onBroken?.call();
      }
    } finally {
      codec?.dispose();
    }
  }

  void _show(ui.Image image, {required bool isFirst}) {
    final old = _image;
    setState(() => _image = image);
    old?.dispose();
    if (isFirst) widget.onDrawn?.call(Size(image.width.toDouble(), image.height.toDouble()));
  }

  /// When the next frame is due, and the window draws.
  Future<void> _after(Duration duration) {
    final due = _due = Completer<void>();
    // As browsers do it for one that says no time.
    final time = duration > const Duration(milliseconds: 10) ? duration : const Duration(milliseconds: 100);
    void now(Duration _) {
      if (!due.isCompleted) due.complete();
    }

    _next = Timer(time, () => SchedulerBinding.instance.scheduleFrameCallback(now));
    return due.future;
  }

  @override
  Widget build(BuildContext context) => switch (widget.instead) {
    final instead? when _isBroken => instead,
    _ => RawImage(image: _image, fit: widget.fit),
  };
}

/// One picture over the whole window. A pinch, a wheel or the keys make it larger; Escape, the device's back and the
/// button close it.
class _Large extends StatefulWidget {
  const _Large({required this.bytes, required this.words, required this.onClose});
  final Uint8List bytes;
  final String words;
  final VoidCallback onClose;

  @override
  State<_Large> createState() => _LargeState();
}

class _LargeState extends State<_Large> {
  static const _most = 6.0;
  final _zoom = TransformationController();

  @override
  void dispose() {
    _zoom.dispose();
    super.dispose();
  }

  /// By the keys, around the middle.
  void _by(double factor) {
    final now = _zoom.value.getMaxScaleOnAxis();
    final to = (now * factor).clamp(1.0, _most);
    final middle = MediaQuery.sizeOf(context).center(Offset.zero);
    _zoom.value = to == 1
        ? Matrix4.identity()
        : (Matrix4.identity()
            ..translateByDouble(middle.dx, middle.dy, 0, 1)
            ..scaleByDouble(to / now, to / now, 1, 1)
            ..translateByDouble(-middle.dx, -middle.dy, 0, 1)
            ..multiply(_zoom.value));
  }

  @override
  Widget build(BuildContext context) {
    final window = MediaQuery.sizeOf(context);
    final side = min(_longest, (window.longestSide * MediaQuery.devicePixelRatioOf(context) * 2).ceil());
    return Closes(
      onClose: widget.onClose,
      child: BlockSemantics(
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
            const CharacterActivator('+'): () => _by(1.5),
            const CharacterActivator('='): () => _by(1.5),
            const CharacterActivator('-'): () => _by(1 / 1.5),
          },
          child: FocusScope(
            autofocus: true,
            child: Semantics(
              container: true,
              explicitChildNodes: true,
              scopesRoute: true,
              namesRoute: true,
              label: widget.words,
              child: ColoredBox(
                color: context.talk.background,
                child: Stack(
                  children: [
                    Positioned.fill(
                      child: Semantics(
                        image: true,
                        label: widget.words,
                        child: InteractiveViewer(
                          transformationController: _zoom,
                          maxScale: _most,
                          child: Pixels(widget.bytes, side: side, moves: !Motion.isReduced(context)),
                        ),
                      ),
                    ),
                    SafeArea(
                      child: Align(
                        alignment: Alignment.topRight,
                        child: Padding(
                          padding: const EdgeInsets.all(12),
                          child: RoundButton(Pic.close, label: t.conversation.picture.close, onPress: widget.onClose),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
