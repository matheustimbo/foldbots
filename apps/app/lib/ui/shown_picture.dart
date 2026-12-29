import 'dart:async';
import 'dart:math';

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
// than they are drawn. What a bot shows is not trusted: whatever cannot be drawn says so in words, in its place.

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
                      : _Pixels(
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

/// The picture itself, decoded with no side longer than [side] pixels. With less motion asked for, only its first frame.
class _Pixels extends StatefulWidget {
  const _Pixels(this.bytes, {required this.side, this.onDrawn, this.onBroken});
  final Uint8List bytes;
  final int side;
  final ValueChanged<Size>? onDrawn;
  final VoidCallback? onBroken;

  @override
  State<_Pixels> createState() => _PixelsState();
}

class _PixelsState extends State<_Pixels> {
  /// The size on screen may change by a pixel at a time, and each size is decoded anew: only a much larger one is worth it.
  late int _side = widget.side;
  late ImageProvider _image = _provider();
  ImageStream? _stream;
  late final ImageStreamListener _listener = ImageStreamListener((info, _) {
    final size = Size(info.image.width.toDouble(), info.image.height.toDouble());
    info.dispose();
    _once(() {
      // One is enough, and who hears of each keeps a picture moving that has to be still.
      _stream?.removeListener(_listener);
      widget.onDrawn?.call(size);
    });
  }, onError: (_, _) => _once(() => widget.onBroken?.call()));

  ImageProvider _provider() =>
      ResizeImage(MemoryImage(widget.bytes), width: _side, height: _side, policy: ResizeImagePolicy.fit);

  /// It may answer in the middle of a build.
  void _once(VoidCallback tell) => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) tell();
  });

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _listen();
  }

  @override
  void didUpdateWidget(_Pixels old) {
    super.didUpdateWidget(old);
    if (identical(old.bytes, widget.bytes) && widget.side <= _side * 1.5) return;
    _side = widget.side;
    _image = _provider();
    _listen();
  }

  void _listen() {
    final stream = _image.resolve(createLocalImageConfiguration(context));
    if (stream.key == _stream?.key) return;
    _stream?.removeListener(_listener);
    _stream = stream..addListener(_listener);
  }

  @override
  void dispose() {
    _stream?.removeListener(_listener);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Image(
    image: _image,
    fit: BoxFit.contain,
    excludeFromSemantics: true,
    gaplessPlayback: true,
    errorBuilder: (_, _, _) => const SizedBox.shrink(),
  );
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
                          child: _Pixels(widget.bytes, side: side),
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
