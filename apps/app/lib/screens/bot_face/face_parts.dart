import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../words/words.dart';
import '../new_bot/make_frame.dart';
import '../new_bot/picks.dart';
import 'look_face.dart';
import 'part_names.dart';

/// "Menta, curioso".
String lookInWords(Look look) {
  final drawn = drawnParts(look);
  return t.face.both(paintName(drawn.color), temperName(drawn.temperament));
}

/// The bot over what is said of it, drawn as it will be. [drawn] counts the faces drawn at random: each comes in with a
/// hop.
class BotOnTop extends StatelessWidget {
  const BotOnTop({
    required this.look,
    required this.stage,
    required this.name,
    this.activity = BotActivityKnown.idle,
    this.drawn = 0,
    this.under,
    this.space = const EdgeInsets.fromLTRB(16, 2, 16, 14),
    super.key,
  });
  final Look look;
  final Stage stage;
  final Widget name;
  final BotActivity activity;
  final int drawn;
  final Widget? under;
  final EdgeInsets space;

  @override
  Widget build(BuildContext context) => Padding(
    padding: space,
    child: Column(
      children: [
        SizedBox(
          width: stage.width,
          height: stage.height,
          child: Center(
            child: _Hop(
              key: ValueKey(drawn),
              hops: drawn > 0,
              child: LookFace(look, size: stage.face, activity: activity),
            ),
          ),
        ),
        name,
        if (under case final under?) Padding(padding: const EdgeInsets.only(top: 11), child: under),
      ],
    ),
  );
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
    final drawn = drawnParts(look);
    return switch (part) {
      FacePart.shape => _of(drawn.shape, lookShapes, shapeNames, (each) => lookWith(look, shape: each)),
      FacePart.eyes => _of(drawn.eyes, lookEyes, eyeNames, (each) => lookWith(look, eyes: each)),
      FacePart.mouth => _of(drawn.mouth, lookMouths, mouthNames, (each) => lookWith(look, mouth: each)),
      FacePart.cheek => _of(drawn.cheek, lookCheeks, cheekNames, (each) => lookWith(look, cheek: each)),
    };
  }

  Widget _of<T extends Object>(T chosen, List<T> values, Map<T, String> names, Look Function(T) withIt) => Choices<T>(
    label: part.title,
    value: chosen,
    onPick: (value) => onLook(withIt(value)),
    child: _Cells(
      columns: part == FacePart.shape ? (wide ? 8 : 4) : (wide ? 6 : 3),
      gap: 8,
      children: [
        for (final value in values)
          PickOne<T>(
            key: ValueKey(value),
            value: value,
            label: names[value],
            builder: (context, {required isChosen, required isOver}) => _FaceCell(
              isChosen: isChosen,
              isOver: isOver,
              least: 62,
              child: Center(child: LookFace(withIt(value), size: 50, still: true)),
            ),
          ),
      ],
    ),
  );
}

class _FaceCell extends StatelessWidget {
  const _FaceCell({required this.isChosen, required this.isOver, required this.least, required this.child});
  final bool isChosen;
  final bool isOver;
  final double least;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: isOver ? color.hover : FaceGround.of(context) ?? color.sheet,
        borderRadius: const BorderRadius.all(Radius.circular(12)),
        border: isChosen ? Border.all(color: color.text, width: 2) : null,
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: least),
        child: Stack(
          children: [
            Center(child: child),
            if (isChosen)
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
  Widget build(BuildContext context) => Choices<BotColorKnown>(
    label: paintTitle,
    value: drawnParts(look).color,
    onPick: (color) => onLook(lookWith(look, color: color)),
    child: _Cells(
      columns: wide ? 10 : 5,
      gap: 4,
      children: [
        for (final color in lookColors)
          PickOne<BotColorKnown>(
            key: ValueKey(color),
            value: color,
            label: paintName(color),
            builder: (context, {required isChosen, required isOver}) => SizedBox(
              height: 46,
              child: Center(child: _Paint(color, isChosen: isChosen)),
            ),
          ),
      ],
    ),
  );
}

class _Paint extends StatelessWidget {
  const _Paint(this.color, {required this.isChosen});
  final BotColorKnown color;
  final bool isChosen;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      shape: BoxShape.circle,
      color: botColors[BotPaint.values.byName(color.name).index],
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

  @override
  Widget build(BuildContext context) {
    // Under 360, or with letters as large as there, one in a line and no face beside it.
    final narrow = MediaQuery.widthOf(context) < 22.5 * MediaQuery.textScalerOf(context).scale(16);
    return Choices<TemperamentKnown>(
      label: temperamentTitle,
      value: drawnParts(look).temperament,
      onPick: (temper) => onLook(lookWith(look, temperament: temper)),
      child: _Cells(
        columns: narrow ? 1 : 2,
        gap: 8,
        children: [
          for (final temper in lookTemperaments)
            PickOne<TemperamentKnown>(
              key: ValueKey(temper),
              value: temper,
              label: '${temperName(temper)}: ${t.face.tempers(temper)}',
              builder: (context, {required isChosen, required isOver}) => _FaceCell(
                isChosen: isChosen,
                isOver: isOver,
                least: 60,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(9, 6, 8, 6),
                  child: Row(
                    children: [
                      if (!narrow) ...[
                        LookFace(lookWith(look, temperament: temper), size: 42, still: true),
                        const SizedBox(width: 9),
                      ],
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text(temperName(temper), style: TextStyles.strong),
                            Text(
                              t.face.tempers(temper),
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
