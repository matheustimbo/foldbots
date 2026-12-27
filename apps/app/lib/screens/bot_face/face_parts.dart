import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../shell/layout.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/carry.dart';
import '../../ui/moved.dart';
import '../../ui/picks.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../words/words.dart';

/// The parts that are chosen, in the order of their tabs. The options and their names are the package's own.
enum FacePart { shape, paint, eyes, mouth, cheek, temper }

String partTitle(FacePart part) => switch (part) {
  FacePart.shape => ptBR.partTitles.shape,
  FacePart.eyes => ptBR.partTitles.eyes,
  FacePart.mouth => ptBR.partTitles.mouth,
  FacePart.cheek => ptBR.partTitles.cheek,
  FacePart.paint => ptBR.partTitles.paint,
  FacePart.temper => ptBR.partTitles.temperament,
};

/// "Menta, curioso".
String lookInWords(Look look) {
  final drawn = lookOf(look);
  return t.face.both(ptBR.paints[drawn.paint.index], ptBR.temperaments[drawn.temperament.index].name);
}

/// [look] with some of its parts others.
Look _with(
  Look look, {
  Shape? shape,
  BotColor? color,
  Eyes? eyes,
  Mouth? mouth,
  Cheek? cheek,
  Temperament? temperament,
}) => Look(
  shape: shape ?? look.shape,
  color: color ?? look.color,
  eyes: eyes ?? look.eyes,
  mouth: mouth ?? look.mouth,
  cheek: cheek ?? look.cheek,
  temperament: temperament ?? look.temperament,
);

/// Whether the owner is writing: the bot looks at it, and for a while after.
final class Typing extends ValueNotifier<bool> {
  Typing() : super(false);
  static const quiet = Duration(milliseconds: 3000);
  Timer? _over;

  void typed() {
    value = true;
    _over?.cancel();
    _over = Timer(quiet, () => value = false);
  }

  @override
  void dispose() {
    _over?.cancel();
    super.dispose();
  }
}

/// The bot over its fields, drawn as it will be. It takes each change with a little of its weight.
class BotOnTop extends StatelessWidget {
  const BotOnTop({
    required this.look,
    required this.carries,
    required this.under,
    this.state = FoldieState.idle,
    this.typing,
    this.size = Sizes.formFace,
    super.key,
  });
  final Look look;

  /// Whose face it is, for a page that it goes to or comes from.
  final ({Object id, FacePlace place}) carries;
  final FoldieState state;
  final ValueListenable<bool>? typing;
  final double size;

  /// Null: nothing.
  final Widget? under;

  /// In a window with little height.
  static const _low = 60.0;

  @override
  Widget build(BuildContext context) {
    final low = MediaQuery.heightOf(context) <= 660;
    final wide = context.shellWidth.beside;
    return Padding(
      padding: EdgeInsets.fromLTRB(0, low ? 0 : 5, 0, low ? 8 : (wide ? 20 : 18)),
      child: Column(
        children: [
          CarryPoint(
            id: carries.id,
            place: carries.place,
            child: _Face(look: look, state: state, typing: typing, size: low ? _low : size),
          ),
          if (under case final under?) Padding(padding: const EdgeInsets.only(top: 11), child: under),
        ],
      ),
    );
  }
}

class _Face extends StatefulWidget {
  const _Face({required this.look, required this.state, required this.typing, required this.size});
  final Look look;
  final FoldieState state;
  final ValueListenable<bool>? typing;
  final double size;

  @override
  State<_Face> createState() => _FaceState();
}

class _FaceState extends State<_Face> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  static const _never = AlwaysStoppedAnimation(false);
  static const _samples = 80;
  final _face = FoldieController();
  late final _changes = AnimationController(vsync: this, duration: Motion.morph, value: 1)
    ..addStatusListener((status) {
      if (status.isCompleted) setState(_clearMorph);
    });

  List<Offset>? _fromPoints;
  List<Offset>? _toPoints;
  int _shift = 0;
  Color? _fromColor;
  Color? _toColor;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  void _clearMorph() {
    _fromPoints = null;
    _toPoints = null;
    _fromColor = null;
    _toColor = null;
    _shift = 0;
  }

  static List<Offset> _sample(Path path) {
    final metrics = path.computeMetrics().toList();
    if (metrics.isEmpty) return const [];
    final metric = metrics.first;
    final len = metric.length;
    return [for (var i = 0; i < _samples; i++) metric.getTangentForOffset(len * i / _samples)!.position];
  }

  static double _spring(double t) => 1 - math.exp(-6.2 * t) * math.cos(6.6 * t);

  List<Offset> _currentPoints() {
    final from = _fromPoints!;
    final to = _toPoints!;
    final u = _spring(_changes.value);
    return [for (var j = 0; j < _samples; j++) Offset.lerp(from[(j + _shift) % _samples], to[j], u)!];
  }

  Color _currentColor() => Color.lerp(_fromColor, _toColor, _spring(_changes.value).clamp(0.0, 1.0))!;

  static int _bestShift(List<Offset> from, List<Offset> to) {
    var minDist = double.infinity;
    var best = 0;
    for (var k = 0; k < _samples; k++) {
      var sum = 0.0;
      for (var j = 0; j < _samples; j += 4) {
        final a = from[(j + k) % _samples];
        final b = to[j];
        final dx = a.dx - b.dx;
        final dy = a.dy - b.dy;
        sum += dx * dx + dy * dy;
      }
      if (sum < minDist) {
        minDist = sum;
        best = k;
      }
    }
    return best;
  }

  @override
  void didUpdateWidget(_Face old) {
    super.didUpdateWidget(old);
    if (old.look == widget.look) return;
    _face.react(FoldieReaction.tap);
    if (Motion.isReduced(context)) {
      _clearMorph();
      _changes.value = 1;
      return;
    }
    final oldDrawn = lookOf(old.look);
    final newDrawn = lookOf(widget.look);
    final shapeOrPaintChanged = oldDrawn.shape != newDrawn.shape || oldDrawn.paint != newDrawn.paint;
    if (shapeOrPaintChanged) {
      final from = _fromPoints != null && _toPoints != null && _changes.isAnimating
          ? _currentPoints()
          : _sample(foldieSheetPath(oldDrawn, state: old.state, size: old.size));
      final fromColor = _fromColor != null && _toColor != null && _changes.isAnimating
          ? _currentColor()
          : colorOf(oldDrawn.paint);
      final to = _sample(foldieSheetPath(newDrawn, state: widget.state, size: widget.size));
      if (from.length == _samples && to.length == _samples) {
        _fromPoints = from;
        _toPoints = to;
        _shift = _bestShift(from, to);
        _fromColor = fromColor;
        _toColor = colorOf(newDrawn.paint);
      } else {
        _clearMorph();
      }
    } else {
      _clearMorph();
    }
    unawaited(_changes.forward(from: 0));
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(() {
    _clearMorph();
    _changes.value = 1;
    if (mounted) setState(() {});
  });

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _changes.dispose();
    super.dispose();
  }

  Drawn? _drawn(RenderBox place) {
    if (!_changes.isAnimating) return null;
    final at = (_changes.value * 350 / 330).clamp(0.0, 1.0);
    final center = place.size.center(Offset.zero);
    return (
      alpha: 1,
      at: Matrix4.translationValues(center.dx, center.dy, 0)
        ..scaleByDouble(
          along(at, const [(0, 1.01), (0.64, 0.995), (1, 1)]),
          along(at, const [(0, 0.94), (0.64, 1.035), (1, 1)]),
          1,
          1,
        )
        ..translateByDouble(-center.dx, -center.dy, 0, 1),
    );
  }

  @override
  Widget build(BuildContext context) {
    final drawnLook = lookOf(widget.look);
    final morphing = _fromPoints != null && _toPoints != null && _changes.isAnimating;
    return Drawing(
      listens: _changes,
      as: _drawn,
      child: morphing
          ? CustomPaint(
              size: Size.square(widget.size),
              painter: _MorphPainter(
                progress: _changes,
                look: drawnLook,
                state: widget.state,
                from: _fromPoints!,
                to: _toPoints!,
                shift: _shift,
                fromColor: _fromColor!,
                toColor: _toColor!,
              ),
            )
          : ValueListenableBuilder(
              valueListenable: widget.typing ?? _never,
              builder: (context, typing, _) => Foldie(
                look: drawnLook,
                state: widget.state,
                name: '',
                size: widget.size,
                controller: _face,
                modifiers: typing ? const {FoldieModifier.typing} : const {},
                decorative: true,
                gestures: FoldieGestures.tap,
              ),
            ),
    );
  }
}

class _MorphPainter extends CustomPainter {
  _MorphPainter({
    required this.progress,
    required this.look,
    required this.state,
    required this.from,
    required this.to,
    required this.shift,
    required this.fromColor,
    required this.toColor,
  }) : super(repaint: progress);

  final Animation<double> progress;
  final FoldieLook look;
  final FoldieState state;
  final List<Offset> from;
  final List<Offset> to;
  final int shift;
  final Color fromColor;
  final Color toColor;

  @override
  void paint(Canvas canvas, Size size) {
    final t = progress.value.clamp(0.0, 1.0);
    final u = _FaceState._spring(t);
    final n = to.length;
    final path = Path();
    for (var j = 0; j < n; j++) {
      final p = Offset.lerp(from[(j + shift) % n], to[j], u)!;
      if (j == 0) {
        path.moveTo(p.dx, p.dy);
      } else {
        path.lineTo(p.dx, p.dy);
      }
    }
    path.close();
    final elapsedMs = t * Motion.morph.inMilliseconds;
    final flapOpacity = ((elapsedMs - 110) / 150).clamp(0.0, 1.0);
    paintFoldieMorph(
      canvas,
      size.width,
      look,
      sheet: path,
      skin: Color.lerp(fromColor, toColor, u.clamp(0.0, 1.0))!,
      flapOpacity: flapOpacity,
      state: state,
    );
  }

  @override
  bool shouldRepaint(_MorphPainter old) =>
      old.look != look || old.state != state || old.from != from || old.to != to || old.shift != shift;
}

/// What the bot does and its name, as they were written so far.
class BotCalled extends StatelessWidget {
  const BotCalled({required this.name, required this.job, super.key});
  final String name;
  final String job;

  @override
  Widget build(BuildContext context) {
    final (called, does) = (displayName(tidy(name)), displayName(tidy(job)));
    return Text.rich(
      TextSpan(
        children: [
          if (does != '') TextSpan(text: isolate(does)),
          if (does != '' && called != '') const TextSpan(text: ' '),
          if (called != '')
            TextSpan(
              text: isolate(called),
              style: does == '' ? null : TextStyles.hint.copyWith(color: context.talk.support),
            ),
          // Its line stays as the first letter comes.
          if (does == '' && called == '') const TextSpan(text: '\u00a0'),
        ],
      ),
      style: TextStyles.title,
      textAlign: TextAlign.center,
    );
  }
}

/// Square cells, four in a line, and five where there is room.
class _Cells extends StatelessWidget {
  const _Cells({required this.children});
  final List<Widget> children;

  static const _gap = 9.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final columns = room.maxWidth >= 420 ? 5 : 4;
      final wide = (room.maxWidth - _gap * (columns - 1)) / columns;
      return Wrap(
        spacing: _gap,
        runSpacing: _gap,
        // Of what is left by a division nothing is over.
        children: [for (final child in children) SizedBox.square(dimension: wide - 0.01, child: child)],
      );
    },
  );
}

/// The choices of a part of the face: the bot's own face with each, the colours, or the tempers and what each means.
class FaceGrid extends StatelessWidget {
  const FaceGrid({required this.part, required this.look, required this.onLook, super.key});
  final FacePart part;
  final Look look;
  final ValueChanged<Look> onLook;

  @override
  Widget build(BuildContext context) {
    final drawn = lookOf(look);
    return switch (part) {
      FacePart.shape => _faces(
        FoldieShape.values,
        ptBR.shapes,
        drawn.shape,
        (each) => drawn.copyWith(shape: each),
        (each) => _with(look, shape: ShapeKnown.values.byName(each.name)),
      ),
      FacePart.eyes => _faces(
        FoldieEyes.values,
        ptBR.eyes,
        drawn.eyes,
        (each) => drawn.copyWith(eyes: each),
        (each) => _with(look, eyes: EyesKnown.values.byName(each.name)),
      ),
      FacePart.mouth => _faces(
        FoldieMouth.values,
        ptBR.mouths,
        drawn.mouth,
        (each) => drawn.copyWith(mouth: each),
        (each) => _with(look, mouth: MouthKnown.values.byName(each.name)),
      ),
      FacePart.cheek => _faces(
        FoldieCheek.values,
        ptBR.cheeks,
        drawn.cheek,
        (each) => drawn.copyWith(cheek: each),
        (each) => _with(look, cheek: CheekKnown.values.byName(each.name)),
      ),
      FacePart.paint => _cells(
        FoldiePaint.values,
        ptBR.paints,
        drawn.paint,
        _Paint.new,
        (each) => _with(look, color: BotColorKnown.values.byName(each.name)),
      ),
      FacePart.temper => WashBox(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: SheetRow.side),
          child: Picks<FoldieTemperament>(
            label: partTitle(part),
            value: drawn.temperament,
            onPick: (temper) => onLook(_with(look, temperament: _known(temper))),
            picks: [
              for (final temper in FoldieTemperament.values)
                Pick(value: temper, name: ptBR.temperaments[temper.index].name, says: t.face.tempers(_known(temper))),
            ],
          ),
        ),
      ),
    };
  }

  static TemperamentKnown _known(FoldieTemperament temper) => TemperamentKnown.values.byName(temper.name);

  Widget _faces<T extends Enum>(
    List<T> values,
    List<String> names,
    T chosen,
    FoldieLook Function(T) drawn,
    Look Function(T) taken,
  ) => _cells(
    values,
    names,
    chosen,
    (value) => FoldieStill(look: drawn(value), state: FoldieState.idle, name: '', size: 48, decorative: true),
    taken,
  );

  Widget _cells<T extends Enum>(
    List<T> values,
    List<String> names,
    T chosen,
    Widget Function(T) shows,
    Look Function(T) taken,
  ) => Radios<T>(
    label: partTitle(part),
    value: chosen,
    onPick: (value) => onLook(taken(value)),
    child: _Cells(
      children: [
        for (final value in values)
          Builder(
            key: ValueKey(value),
            builder: (context) => RadioPress<T>(
              value: value,
              label: names[value.index],
              color: context.fold.color.wash,
              chosenColor: context.tint.withValues(alpha: 0.1),
              hoverColor: context.fold.color.hover,
              radius: _radius,
              builder: (context, {required chosen}) => DecoratedBox(
                decoration: BoxDecoration(
                  borderRadius: _radius,
                  border: chosen ? Border.all(color: context.tint, width: 1.5) : null,
                ),
                child: Center(child: shows(value)),
              ),
            ),
          ),
      ],
    ),
  );

  static const _radius = BorderRadius.all(Radius.circular(Sizes.choiceRadius));
}

class _Paint extends StatelessWidget {
  const _Paint(this.paint);
  final FoldiePaint paint;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(shape: BoxShape.circle, color: botColors[BotPaint.values.byName(paint.name).index]),
    child: const SizedBox.square(dimension: 33),
  );
}
