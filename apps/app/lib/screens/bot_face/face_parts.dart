import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../new_bot/make_frame.dart';

/// The parts that are chosen among faces. The options and their names are the package's own.
enum FacePart { shape, eyes, mouth, cheek }

String partTitle(FacePart part) => switch (part) {
  FacePart.shape => ptBR.partTitles.shape,
  FacePart.eyes => ptBR.partTitles.eyes,
  FacePart.mouth => ptBR.partTitles.mouth,
  FacePart.cheek => ptBR.partTitles.cheek,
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

/// The bot over what is said of it, drawn as it will be. [drawn] counts the faces drawn at random: each comes in with a
/// hop.
class BotOnTop extends StatefulWidget {
  const BotOnTop({
    required this.look,
    required this.stage,
    required this.name,
    this.state = FoldieState.idle,
    this.typing,
    this.drawn = 0,
    this.under,
    this.space = const EdgeInsets.fromLTRB(16, 2, 16, 14),
    super.key,
  });
  final Look look;
  final Stage stage;
  final Widget name;
  final FoldieState state;
  final ValueListenable<bool>? typing;
  final int drawn;
  final Widget? under;
  final EdgeInsets space;

  @override
  State<BotOnTop> createState() => _BotOnTopState();
}

class _BotOnTopState extends State<BotOnTop> {
  static const _never = AlwaysStoppedAnimation(false);
  final _face = FoldieController();

  @override
  void didUpdateWidget(BotOnTop oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.look != widget.look) _face.react(FoldieReaction.tap);
  }

  @override
  Widget build(BuildContext context) {
    final BotOnTop(:look, :stage, :state, :drawn) = widget;
    return Padding(
      padding: widget.space,
      child: Column(
        children: [
          SizedBox(
            width: stage.width,
            height: stage.height,
            child: Center(
              child: _Hop(
                key: ValueKey(drawn),
                hops: drawn > 0,
                child: ValueListenableBuilder(
                  valueListenable: widget.typing ?? _never,
                  builder: (context, typing, _) => Foldie(
                    look: lookOf(look),
                    state: state,
                    name: '',
                    size: stage.face,
                    controller: _face,
                    modifiers: typing ? const {FoldieModifier.typing} : const {},
                    decorative: true,
                    gestures: FoldieGestures.tap,
                  ),
                ),
              ),
            ),
          ),
          widget.name,
          if (widget.under case final under?) Padding(padding: const EdgeInsets.only(top: 11), child: under),
        ],
      ),
    );
  }
}

class _Hop extends StatelessWidget {
  const _Hop({required this.hops, required this.child, super.key});
  final bool hops;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder(
    tween: Tween(begin: hops ? 0.0 : 1.0, end: 1.0),
    duration: Motion.of(context, const Duration(milliseconds: 500)),
    curve: const Cubic(0.2, 0.9, 0.3, 1.15),
    child: child,
    builder: (context, at, child) => Opacity(
      opacity: at.clamp(0, 1),
      child: Transform.rotate(
        angle: (1 - at) * -9 * pi / 180,
        child: Transform.scale(scale: 0.6 + 0.4 * at, child: child),
      ),
    ),
  );
}

/// What the bot does and its name, as they were written so far. [holds]: a word stands for the one that is missing.
class BotCalled extends StatelessWidget {
  const BotCalled({required this.name, required this.job, this.holdsName = false, this.holdsJob = false, super.key});
  final String name;
  final String job;
  final bool holdsName;
  final bool holdsJob;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final (called, does) = (displayName(tidy(name)), displayName(tidy(job)));
    final faint = TextStyle(color: talk.dates, fontWeight: FontWeight.w400);
    final beside = TextStyles.hint.copyWith(color: talk.support);
    final hasJob = does != '' || holdsJob;
    final hasName = called != '' || holdsName;
    return Text.rich(
      TextSpan(
        children: [
          if (hasJob) TextSpan(text: isolate(does == '' ? t.newBot.parts.job : does), style: does == '' ? faint : null),
          if (hasJob && hasName) const TextSpan(text: ' '),
          if (hasName)
            TextSpan(
              text: isolate(called == '' ? t.newBot.parts.name : called),
              style: called == ''
                  ? beside.merge(faint)
                  : hasJob
                  ? beside
                  : null,
            ),
          // Its line stays as the first letter comes.
          if (!hasJob && !hasName) const TextSpan(text: '\u00a0'),
        ],
      ),
      style: TextStyles.title,
      textAlign: TextAlign.center,
    );
  }
}

/// Cells of the same width, [columns] in a line, each line as tall as its tallest.
class _Cells extends StatelessWidget {
  const _Cells({required this.columns, required this.gap, required this.children});
  final int columns;
  final double gap;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: gap,
    children: [
      for (var from = 0; from < children.length; from += columns)
        IntrinsicHeight(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: gap,
            children: [
              for (var i = from; i < from + columns; i++)
                Expanded(child: i < children.length ? children[i] : const SizedBox.shrink()),
            ],
          ),
        ),
    ],
  );
}

/// The forms, the eyes, the mouths or the extras: the bot's own face with each.
class FaceGrid extends StatelessWidget {
  const FaceGrid({required this.part, required this.look, required this.onLook, required this.wide, super.key});
  final FacePart part;
  final Look look;
  final ValueChanged<Look> onLook;

  /// There is room for all of them in fewer lines.
  final bool wide;

  @override
  Widget build(BuildContext context) {
    final drawn = lookOf(look);
    final hover = context.fold.color.hover;
    final option = FaceGround.of(context) ?? context.fold.color.sheet;
    return switch (part) {
      FacePart.shape => _of(
        option,
        hover,
        FoldieShape.values,
        ptBR.shapes,
        drawn.shape,
        (each) => drawn.copyWith(shape: each),
        (each) => _with(look, shape: ShapeKnown.values.byName(each.name)),
      ),
      FacePart.eyes => _of(
        option,
        hover,
        FoldieEyes.values,
        ptBR.eyes,
        drawn.eyes,
        (each) => drawn.copyWith(eyes: each),
        (each) => _with(look, eyes: EyesKnown.values.byName(each.name)),
      ),
      FacePart.mouth => _of(
        option,
        hover,
        FoldieMouth.values,
        ptBR.mouths,
        drawn.mouth,
        (each) => drawn.copyWith(mouth: each),
        (each) => _with(look, mouth: MouthKnown.values.byName(each.name)),
      ),
      FacePart.cheek => _of(
        option,
        hover,
        FoldieCheek.values,
        ptBR.cheeks,
        drawn.cheek,
        (each) => drawn.copyWith(cheek: each),
        (each) => _with(look, cheek: CheekKnown.values.byName(each.name)),
      ),
    };
  }

  Widget _of<T extends Enum>(
    Color option,
    Color hover,
    List<T> values,
    List<String> names,
    T chosen,
    FoldieLook Function(T) drawn,
    Look Function(T) taken,
  ) => Radios<T>(
    label: partTitle(part),
    value: chosen,
    onPick: (value) => onLook(taken(value)),
    child: _Cells(
      columns: part == FacePart.shape ? (wide ? 8 : 4) : (wide ? 6 : 3),
      gap: 8,
      children: [
        for (final value in values)
          RadioPress<T>(
            key: ValueKey(value),
            value: value,
            label: names[value.index],
            color: option,
            hoverColor: hover,
            radius: _cell,
            builder: (context, {required chosen}) =>
                _FaceCell(isChosen: chosen, least: 62, child: _still(drawn(value), 50)),
          ),
      ],
    ),
  );
}

Widget _still(FoldieLook look, double size) =>
    FoldieStill(look: look, state: FoldieState.idle, name: '', size: size, decorative: true);

const _cell = BorderRadius.all(Radius.circular(12));

class _FaceCell extends StatelessWidget {
  const _FaceCell({required this.isChosen, required this.least, required this.child, this.ticks = true});
  final bool isChosen;
  final double least;
  final Widget child;

  /// The chosen one has a mark too, where nothing is written in it.
  final bool ticks;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: _cell,
        border: isChosen ? Border.all(color: color.text, width: 2) : null,
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: least),
        child: Stack(
          children: [
            Center(child: child),
            if (isChosen && ticks)
              Positioned(
                top: 5,
                right: 5,
                child: DecoratedBox(
                  decoration: BoxDecoration(shape: BoxShape.circle, color: color.text),
                  child: SizedBox.square(
                    dimension: 18,
                    child: Center(child: PicIcon(Pic.check, size: 12, stroke: 3.4, color: context.talk.background)),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// What the choices of a face stand on, when that is not the page.
class FaceGround extends InheritedWidget {
  const FaceGround({required this.option, required this.under, required super.child, super.key});

  /// Of each choice.
  final Color option;

  /// Around the choices.
  final Color under;

  static Color? of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<FaceGround>()?.option;
  static Color underOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<FaceGround>()?.under ?? context.talk.background;

  @override
  bool updateShouldNotify(FaceGround old) => old.option != option || old.under != under;
}

class PaintGrid extends StatelessWidget {
  const PaintGrid({required this.look, required this.onLook, required this.wide, super.key});
  final Look look;
  final ValueChanged<Look> onLook;
  final bool wide;

  @override
  Widget build(BuildContext context) => Radios<FoldiePaint>(
    label: ptBR.partTitles.paint,
    value: lookOf(look).paint,
    onPick: (paint) => onLook(_with(look, color: BotColorKnown.values.byName(paint.name))),
    child: _Cells(
      columns: wide ? 10 : 5,
      gap: 4,
      children: [
        for (final paint in FoldiePaint.values)
          RadioPress<FoldiePaint>(
            key: ValueKey(paint),
            value: paint,
            label: ptBR.paints[paint.index],
            radius: _cell,
            builder: (context, {required chosen}) => SizedBox(
              height: 46,
              child: Center(child: _Paint(paint, isChosen: chosen)),
            ),
          ),
      ],
    ),
  );
}

class _Paint extends StatelessWidget {
  const _Paint(this.paint, {required this.isChosen});
  final FoldiePaint paint;
  final bool isChosen;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      shape: BoxShape.circle,
      color: botColors[BotPaint.values.byName(paint.name).index],
      boxShadow: isChosen
          ? [
              BoxShadow(color: context.fold.color.text, spreadRadius: 5),
              BoxShadow(color: FaceGround.underOf(context), spreadRadius: 3),
            ]
          : null,
    ),
    child: SizedBox.square(
      dimension: 32,
      child: isChosen ? const Center(child: PicIcon(Pic.check, size: 17, stroke: 3, color: SignColors.ink)) : null,
    ),
  );
}

class TemperGrid extends StatelessWidget {
  const TemperGrid({required this.look, required this.onLook, super.key});
  final Look look;
  final ValueChanged<Look> onLook;

  static TemperamentKnown _known(FoldieTemperament temper) => TemperamentKnown.values.byName(temper.name);
  static String _named(FoldieTemperament temper) => ptBR.temperaments[temper.index].name;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final drawn = lookOf(look);
    // Under 360, or with letters as large as there, one in a line and no face beside it.
    final narrow = MediaQuery.widthOf(context) < 22.5 * MediaQuery.textScalerOf(context).scale(16);
    return Radios<FoldieTemperament>(
      label: ptBR.partTitles.temperament,
      value: drawn.temperament,
      onPick: (temper) => onLook(_with(look, temperament: _known(temper))),
      child: _Cells(
        columns: narrow ? 1 : 2,
        gap: 8,
        children: [
          for (final temper in FoldieTemperament.values)
            RadioPress<FoldieTemperament>(
              key: ValueKey(temper),
              value: temper,
              label: '${_named(temper)}: ${t.face.tempers(_known(temper))}',
              color: FaceGround.of(context) ?? color.sheet,
              hoverColor: color.hover,
              radius: _cell,
              builder: (context, {required chosen}) => _FaceCell(
                isChosen: chosen,
                ticks: false,
                least: 60,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(9, 6, 8, 6),
                  child: Row(
                    children: [
                      if (!narrow) ...[_still(drawn.copyWith(temperament: temper), 42), const SizedBox(width: 9)],
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text(_named(temper), style: TextStyles.strong),
                            Text(
                              t.face.tempers(_known(temper)),
                              style: TextStyles.situation.copyWith(color: context.talk.support),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
