import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'boxes.dart';

/// What arrived out of sight.
enum News { request, message }

/// The owner is at the end of the log when this close to it, in px.
const _endSlack = 32.0;

/// Scrolling this close to the start of the log reads the page before it, in px.
const _olderWithin = 200.0;

/// The owner can go back to the end with one press from further than this, in px, where the button is over no letter.
const _awayFrom = 75.0;
const _jumpRoom = 60.0;

/// Between a letter that is brought into view and the edges of the log, in px.
const _room = 14.0;

/// The owner has seen the answers of a letter after this long: from then on it keeps its place, though others are still
/// on their way.
const _settles = Duration(milliseconds: 500);

enum _Edge { top, bottom }

/// Where one edge of something was, from the top of the log.
typedef _Place<T> = ({T id, _Edge edge, double at});

/// Where the owner is in the log. At the end, it follows what arrives, unless an open letter that waits is on screen:
/// its buttons may be under a finger, so it stays exactly where it is whatever is added above or below it, and what
/// arrived out of sight is [news]. Anywhere else, that letter, or the first message on screen, keeps its place. And the
/// newest whole message on screen, in an app the owner can see, is the one they read up to.
///
/// The log is laid out from its end. What moved for any reason but the owner's own scroll is put back in the same
/// layout, before it is painted.
final class TalkLog with WidgetsBindingObserver {
  TalkLog({required this.onOlder, required this.onSeen}) {
    WidgetsBinding.instance.addObserver(this);
    _keyboard = _keyboardNow;
  }

  final VoidCallback onOlder;
  final void Function(MessageId messageId) onSeen;

  /// Tells of each frame that laid the log out, for what looks where the letters are.
  final laidOut = _Told();
  final news = ValueNotifier<News?>(null);

  /// The end is far, and nothing of a letter is where the button that goes there would be.
  final isAway = ValueNotifier(false);
  late final ScrollController scroll = _LogController();

  final _rows = <_RenderRow>{};
  final _letters = <BotRequestId, _RenderLetter>{};
  final _answers = <BotRequestId, RenderBox>{};
  final _focused = <BotRequestId>{};

  List<BotRequestId> _requests = const [];
  MessageId? _newest;
  bool _hasUnread = false;

  bool _atEnd = true;

  /// The owner changes what is under the log: what takes room from it leaves its end in view.
  bool _yields = false;

  /// The letter the owner just opened. It is brought into view until its answers are there.
  BotRequestId? _opening;

  /// Since when each open letter shows its answers.
  Map<BotRequestId, Duration> _shown = {};

  /// The newest of each when the end was last on screen.
  ({MessageId? message, Set<BotRequestId> requests}) _reached = (message: null, requests: const {});

  List<_Place<BotRequestId>> _letterPlaces = const [];
  _Place<MessageId>? _rowPlace;
  bool _wasAnswerable = true;
  double _height = 0;
  Size _window = Size.zero;
  bool _isTurned = false;
  double _keyboard = 0;
  static double get _keyboardNow =>
      WidgetsBinding.instance.platformDispatcher.views.fold(0, (tall, view) => max(tall, view.viewInsets.bottom));
  double _scrolled = 0;
  bool _heard = false;
  bool _gone = false;

  /// What the conversation has now. [newest]: the newest message of a bot.
  void tell({required List<BotRequestId> requests, required MessageId? newest, required bool hasUnread}) {
    _requests = requests;
    _newest = newest;
    _hasUnread = hasUnread;
    _soon();
  }

  /// The owner goes to what arrived.
  void toNews() {
    _atEnd = true;
    _yields = true; // the sign goes, and the log has its room
    _letterPlaces = const [];
    if (scroll.hasClients) scroll.jumpTo(0);
    _soon();
  }

  /// The owner opens this one.
  void toLetter(BotRequestId requestId) => _opening = requestId;

  /// The owner is about to change what stands under the log.
  void makeRoom() => _yields = true;

  /// The owner's own message brings them to the end.
  void toEnd() {
    _opening = null;
    _atEnd = true;
    _letterPlaces = const [];
    if (scroll.hasClients) scroll.jumpTo(0);
  }

  /// How far [requestId]'s letter was scrolled is no move of it.
  double get scrolledByOwner => _position?.byOwner ?? 0;

  Iterable<BotRequestId> get openLetters => _letters.keys;

  _LogPosition? get _position => scroll.hasClients ? scroll.position as _LogPosition : null;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) => _soon();

  /// A keyboard comes or goes in steps, and what was over it stays over it. The size of the window is the same.
  @override
  void didChangeMetrics() {
    final keyboard = _keyboardNow;
    if (keyboard == _keyboard) return;
    _keyboard = keyboard;
    _isTurned = true;
    _soon();
  }

  void dispose() {
    _gone = true;
    WidgetsBinding.instance.removeObserver(this);
    scroll.dispose();
    news.dispose();
    isAway.dispose();
    laidOut.dispose();
  }

  bool get _answerable => _letters.keys.every(_answers.containsKey);

  double _topOf(RenderBox box, RenderBox log) => box.localToGlobal(Offset.zero, ancestor: log).dy;
  double _edgeOf(RenderBox box, _Edge edge, RenderBox log) =>
      _topOf(box, log) + (edge == _Edge.bottom ? box.size.height : 0);

  /// Puts the log where the owner is, after anything in it or around it may have changed its height. False: it is there.
  bool _settle(_RenderLogViewport log, _LogPosition at, Size window) {
    _heedScroll(at);
    final byOwner = at.byOwner - _scrolled;
    double strayed(RenderBox box, _Edge edge, double was) => _edgeOf(box, edge, log) - was - byOwner;

    final now = _now;
    final still = [
      for (final place in _letterPlaces)
        if (_letters.containsKey(place.id) &&
            (_wasAnswerable || (_shown[place.id] != null && now - _shown[place.id]! > _settles)))
          place,
    ];
    final kept =
        still.where((place) => _focused.contains(place.id)).firstOrNull ??
        still.where((place) => place.edge == _Edge.bottom).lastOrNull ??
        still.firstOrNull;
    final turned = _isTurned || window != _window;
    final wanted = _letters[_opening];
    var by = 0.0;
    if (kept != null && !(_atEnd && (turned || (_yields && log.end - log.start < _height)))) {
      by = -strayed(_letters[kept.id]!, kept.edge, kept.at);
      if (by.abs() >= _still) at.putBack(by);
      if (turned) _bring(_letters[kept.id]!, log, at, by);
    } else {
      at.release();
      if (_atEnd) {
        if (at.pixels > 0 && at.pixels <= _endSlack || at.pixels > 0 && byOwner == 0) {
          by = -at.pixels;
          at.go(0);
        }
      } else if (_rowPlace case final place?) {
        final row = _rows.where((row) => row.messageId == place.id).firstOrNull;
        if (row != null) by = -strayed(row, place.edge, place.at);
        if (by.abs() >= _still) at.putBack(by);
      }
    }
    if (wanted != null) by += _bring(wanted, log, at, by);
    return by.abs() >= _still;
  }

  static const _still = 0.5;

  /// Brings all of a letter into view, or its start when it is taller than the log.
  double _bring(RenderBox letter, _RenderLogViewport log, _LogPosition at, double moved) {
    final top = _topOf(letter, log) + moved;
    final bottom = top + letter.size.height;
    if (bottom + _room <= log.end) return 0;
    final up = min(min(bottom + _room - log.end, top - _room - log.start), max(0.0, at.pixels));
    if (up <= 0) return 0;
    at.go(at.pixels - up);
    return -up;
  }

  /// Only the owner's own scroll takes them from the end: text that grows does not.
  void _heedScroll(_LogPosition at) {
    final by = at.byOwner - _heardAt;
    _heardAt = at.byOwner;
    if (by == 0) return;
    _heard = true;
    _opening = null;
    if (at.pixels <= _endSlack) {
      _atEnd = true;
    } else if (by > 0) {
      _atEnd = false;
    }
  }

  double _heardAt = 0;

  Duration get _now => WidgetsBinding.instance.currentSystemFrameTimeStamp;

  /// What is on screen, once the log is where it should be.
  void _remember(_RenderLogViewport log, _LogPosition at, Size window) {
    final (start, end) = (log.start, log.end);
    final now = _now;
    if (_letterPlaces.isNotEmpty || _opening != null || !_atEnd) {
      _atEnd = at.pixels <= _endSlack && (_atEnd || _answerable);
    }
    if (_opening case final opening? when _answers.containsKey(opening)) _opening = null;
    _shown = {
      for (final id in _letters.keys)
        if (_answers.containsKey(id)) id: _shown[id] ?? now,
    };
    final places = <_Place<BotRequestId>>[];
    for (final MapEntry(key: id, value: letter) in _letters.entries) {
      final top = _topOf(letter, log);
      final bottom = top + letter.size.height;
      if (letter.size.height == 0 || bottom <= start || top >= end) continue;
      // Its answers are at its foot. With any of them in view, that is what stays, also when its last line is under
      // something.
      final answers = _answers[id];
      final from = answers == null ? null : _topOf(answers, log);
      final answersInView = from != null && from < end && from + answers!.size.height > start;
      final edge = bottom <= end + 1 || answersInView ? _Edge.bottom : _Edge.top;
      places.add((id: id, edge: edge, at: edge == _Edge.bottom ? bottom : top));
    }
    _letterPlaces = places;
    _RenderRow? first;
    var firstTop = double.infinity;
    for (final row in _rows) {
      final top = _topOf(row, log);
      if (top + row.size.height > start && top < firstTop) (first, firstTop) = (row, top);
    }
    _rowPlace = first == null ? null : (id: first.messageId, edge: _Edge.top, at: firstTop);
    _wasAnswerable = _answerable;
    _height = end - start;
    _window = window;
    _scrolled = at.byOwner;
    _yields = false;
    _soon();
  }

  bool _waits = false;

  /// What the owner is told of it, after the frame.
  void _soon() {
    if (_waits || _gone) return;
    _waits = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        _waits = false;
        _isTurned = false;
        if (_gone) return;
        _sayNews();
        _see();
        _sayAway();
        final at = _position;
        final scrolled = _heard;
        _heard = false;
        if (scrolled && !_atEnd && at != null && at.maxScrollExtent - at.pixels < _olderWithin) onOlder();
        laidOut.tell();
      })
      ..ensureVisualUpdate();
  }

  void _sayNews() {
    if (!_wasAnswerable) return; // whether the end is here is not known yet
    if (_atEnd) _reached = (message: _newest, requests: _requests.toSet());
    news.value = _requests.any((id) => !_reached.requests.contains(id))
        ? News.request
        : _newest != _reached.message
        ? News.message
        : null;
  }

  void _sayAway() {
    final (log, at) = (_viewport, _position);
    if (log == null || at == null || !log.attached || !log.hasSize) return;
    isAway.value =
        at.pixels > _awayFrom &&
        _letters.values.every((letter) {
          final top = _topOf(letter, log);
          return top >= log.end || top + letter.size.height <= log.end - _jumpRoom;
        });
  }

  void _see() {
    final state = WidgetsBinding.instance.lifecycleState;
    if (!_hasUnread || (state != null && state != AppLifecycleState.resumed)) return;
    final log = _viewport;
    if (log == null || !log.attached || !log.hasSize) return;
    _RenderRow? seen;
    var lowest = double.negativeInfinity;
    for (final row in _rows) {
      if (!row.isWhole || !row.hasSize) continue;
      final bottom = _edgeOf(row, _Edge.bottom, log);
      if (bottom <= log.end + 1 && bottom > lowest) (seen, lowest) = (row, bottom);
    }
    if (seen != null) onSeen(seen.messageId);
  }

  _RenderLogViewport? _viewport;

  /// How much of the log something else is over.
  double get covered => switch (_viewport) {
    null => 0,
    final log => log.coveredTop + log.coveredFoot,
  };
}

final class _Told extends ChangeNotifier {
  void tell() => notifyListeners();
}

class _LogController extends ScrollController {
  @override
  ScrollPosition createScrollPosition(ScrollPhysics physics, ScrollContext context, ScrollPosition? oldPosition) =>
      _LogPosition(physics: physics, context: context, oldPosition: oldPosition);
}

/// How far the log is scrolled, from its end. It tells the owner's scroll from what the log does to stay in place.
class _LogPosition extends ScrollPositionWithSingleContext {
  _LogPosition({required super.physics, required super.context, super.oldPosition});

  /// What the log and its lists put right, and nobody scrolled.
  double _put = 0;

  /// A letter stays where it is also where the conversation has no more to scroll: past its ends for as long as it is
  /// needed, with blank space there.
  double? _held;

  /// How far what is on screen was scrolled, by the owner or for them.
  double get byOwner => (hasPixels ? pixels : 0) - _put;

  /// Moves what is on screen by [by] px, back to where it was.
  void putBack(double by) {
    correctBy(by);
    _held = pixels;
  }

  void release() => _held = null;

  /// Goes to [to] in this layout.
  void go(double to) {
    _put += to - pixels;
    correctPixels(to);
  }

  @override
  void correctBy(double correction) {
    _put += correction;
    super.correctBy(correction);
  }

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    final held = _held;
    if (held == null || (pixels >= minScrollExtent && pixels <= maxScrollExtent)) {
      _held = null;
      return super.applyContentDimensions(minScrollExtent, maxScrollExtent);
    }
    // The owner scrolls back into the conversation, and not further out of it.
    final now = held < minScrollExtent
        ? max(held, min(pixels, minScrollExtent))
        : min(held, max(pixels, maxScrollExtent));
    _held = now;
    return super.applyContentDimensions(min(minScrollExtent, now), max(maxScrollExtent, now));
  }
}

/// The log, from its end up. [slivers] are in that order.
class LogView extends CustomScrollView {
  LogView({required this.log, required super.slivers, super.key}) : super(reverse: true, controller: log.scroll);
  final TalkLog log;

  @override
  Widget buildViewport(BuildContext context, ViewportOffset offset, AxisDirection axisDirection, List<Widget> slivers) {
    final room = LogRoom.maybeOf(context);
    final (top, foot) = (room?.top ?? 0, room?.foot ?? 0);
    return _LogViewport(
      log: log,
      window: MediaQuery.maybeSizeOf(context) ?? Size.zero,
      top: top,
      foot: foot,
      axisDirection: axisDirection,
      offset: offset,
      slivers: [
        SliverToBoxAdapter(child: SizedBox(height: foot)),
        ...slivers,
        SliverToBoxAdapter(child: SizedBox(height: top)),
      ],
    );
  }
}

class _LogViewport extends Viewport {
  _LogViewport({
    required this.log,
    required this.window,
    required this.top,
    required this.foot,
    required super.axisDirection,
    required super.offset,
    required super.slivers,
  });
  final TalkLog log;
  final Size window;
  final double top;
  final double foot;

  @override
  RenderViewport createRenderObject(BuildContext context) => _RenderLogViewport(
    log: log,
    window: window,
    coveredTop: top,
    coveredFoot: foot,
    axisDirection: axisDirection,
    crossAxisDirection: Viewport.getDefaultCrossAxisDirection(context, axisDirection),
    offset: offset,
  );

  @override
  void updateRenderObject(BuildContext context, covariant _RenderLogViewport renderObject) {
    super.updateRenderObject(context, renderObject);
    if (renderObject.coveredTop != top || renderObject.coveredFoot != foot) renderObject.markNeedsLayout();
    renderObject
      ..window = window
      ..coveredTop = top
      ..coveredFoot = foot;
  }
}

class _RenderLogViewport extends RenderViewport implements Covered {
  _RenderLogViewport({
    required this.log,
    required this.window,
    required this.coveredTop,
    required this.coveredFoot,
    required super.axisDirection,
    required super.crossAxisDirection,
    required super.offset,
  });
  final TalkLog log;
  Size window;
  @override
  double coveredTop;
  @override
  double coveredFoot;

  /// Where what is on screen begins and ends.
  double get start => coveredTop;
  double get end => size.height - coveredFoot;

  /// What is brought into view, as by the keyboard, is not left behind what floats over the log.
  @override
  RevealedOffset getOffsetToReveal(RenderObject target, double alignment, {Rect? rect, Axis? axis}) {
    final all = rect ?? target.paintBounds;
    return super.getOffsetToReveal(
      target,
      alignment,
      rect: Rect.fromLTRB(all.left, all.top - coveredTop, all.right, all.bottom + coveredFoot),
      axis: axis,
    );
  }

  /// Each puts the log closer to where it stays: what was not built before has no height yet.
  static const _tries = 6;

  @override
  void performLayout() {
    log._viewport = this;
    final at = offset as _LogPosition;
    super.performLayout();
    for (var i = 0; i < _tries; i++) {
      var moved = false;
      invokeLayoutCallback((_) => moved = log._settle(this, at, window));
      if (!moved) break;
      super.performLayout();
    }
    invokeLayoutCallback((_) => log._remember(this, at, window));
  }

  @override
  void detach() {
    if (log._viewport == this) log._viewport = null;
    super.detach();
  }
}

/// A message in the log.
class LogRow extends SingleChildRenderObjectWidget {
  const LogRow({required this.log, required this.messageId, required this.isWhole, required super.child, super.key});
  final TalkLog log;
  final MessageId messageId;

  /// Its bot finished it, so that the owner can have read it.
  final bool isWhole;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderRow(log, messageId, isWhole: isWhole);
  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) {
    final row = renderObject as _RenderRow;
    if (row.isWhole != isWhole) log._soon();
    row
      ..messageId = messageId
      ..isWhole = isWhole;
  }
}

class _RenderRow extends RenderProxyBox {
  _RenderRow(this.log, this.messageId, {required this.isWhole});
  final TalkLog log;
  MessageId messageId;
  bool isWhole;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    log._rows.add(this);
  }

  @override
  void detach() {
    log._rows.remove(this);
    super.detach();
  }
}

/// An open letter that waits for an answer.
class LogLetter extends StatelessWidget {
  const LogLetter({required this.log, required this.requestId, required this.child, super.key});
  final TalkLog log;
  final BotRequestId requestId;
  final Widget child;

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onFocusChange: (inside) => inside ? log._focused.add(requestId) : log._focused.remove(requestId),
    child: _LetterBox(log: log, requestId: requestId, child: child),
  );
}

class _LetterBox extends SingleChildRenderObjectWidget {
  const _LetterBox({required this.log, required this.requestId, required super.child});
  final TalkLog log;
  final BotRequestId requestId;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderLetter(log, requestId);
}

class _RenderLetter extends RenderProxyBox {
  _RenderLetter(this.log, this.requestId);
  final TalkLog log;
  final BotRequestId requestId;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    log._letters[requestId] = this;
  }

  @override
  void detach() {
    if (log._letters[requestId] == this) log._letters.remove(requestId);
    super.detach();
  }
}

/// The answers of an open letter, or its way to read it again: it is not on its way any more.
class LogAnswers extends SingleChildRenderObjectWidget {
  const LogAnswers({required this.log, required this.requestId, required super.child, super.key});
  final TalkLog log;
  final BotRequestId requestId;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderAnswers(log, requestId);
}

class _RenderAnswers extends RenderProxyBox {
  _RenderAnswers(this.log, this.requestId);
  final TalkLog log;
  final BotRequestId requestId;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    log._answers[requestId] = this;
  }

  @override
  void detach() {
    if (log._answers[requestId] == this) log._answers.remove(requestId);
    super.detach();
  }
}
