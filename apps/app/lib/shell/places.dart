import 'dart:math';
import 'dart:ui' show SemanticsRole;

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../store/groups.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../ui/icon.dart';
import '../ui/menu.dart';
import '../ui/press.dart';
import '../ui/rows.dart';
import '../ui/svg_path.dart';
import '../ui/toast.dart';
import '../words/words.dart';
import 'layout.dart';

/// How long the notice that a place does not exist stays.
const _notYet = Duration(seconds: 5);

/// Says that something does not exist in this version.
void sayMissing(BuildContext context, String place) => Toaster.of(context).say(t.places.notYet(place), stays: _notYet);

enum PlaceName {
  bots(BotPaint.peach),
  tasks(BotPaint.sun),
  routines(BotPaint.iris),
  library(BotPaint.mint),
  settings(BotPaint.grape);

  const PlaceName(this.paint);
  final BotPaint paint;

  String get word => switch (this) {
    bots => t.places.bots,
    tasks => t.places.tasks,
    routines => t.places.routines,
    library => t.places.library,
    settings => t.places.settings,
  };

  /// Those this version has. The others say that they do not exist yet.
  bool get exists => this == bots || this == settings;
}

/// The places of the app: at the foot of the list, or down its side.
class Places extends StatelessWidget {
  const Places({required this.here, required this.bots, required this.settings, this.focusHere, super.key});
  final PlaceName here;

  /// Goes to the list, and to the settings.
  final VoidCallback bots;
  final VoidCallback settings;

  /// Of the place that is open.
  final FocusNode? focusHere;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final aside = context.shellWidth.placesAside;
    final safe = MediaQuery.paddingOf(context);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      role: SemanticsRole.navigation,
      label: t.places.label,
      child: LayoutBuilder(
        builder: (context, box) {
          final narrow = !aside && isNarrow(context, box.maxWidth);
          final tight = !aside && (box.maxWidth < 360);
          Widget place(PlaceName name) => _Place(
            name: name,
            here: name == here,
            aside: aside,
            narrow: narrow,
            focusNode: name == here ? focusHere : null,
            onPress: switch (name) {
              PlaceName.bots => bots,
              PlaceName.settings => settings,
              _ => () => sayMissing(context, name.word),
            },
          );
          return DecoratedBox(
            decoration: BoxDecoration(
              color: aside ? color.menuSide : color.menuBottom,
              border: aside
                  ? Border(
                      right: BorderSide(color: color.menuBorder, width: Sizes.border),
                    )
                  : Border(
                      top: BorderSide(color: color.menuBorder, width: Sizes.border),
                    ),
            ),
            child: aside
                ? SingleChildScrollView(
                    padding: EdgeInsets.fromLTRB(8 + safe.left, 6, 8, safe.bottom),
                    child: Column(
                      spacing: 4,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [for (final name in PlaceName.values) place(name)],
                    ),
                  )
                : Padding(
                    padding: EdgeInsets.fromLTRB((tight ? 2 : 6) + safe.left, 0, tight ? 8 : 12, safe.bottom),
                    child: Row(
                      spacing: tight ? 4 : 8,
                      children: [
                        Expanded(
                          child: Row(children: [for (final name in PlaceName.values) Expanded(child: place(name))]),
                        ),
                        PlusButton(width: tight ? 46 : Sizes.newWidth, height: Sizes.newHeight),
                      ],
                    ),
                  ),
          );
        },
      ),
    );
  }
}

class _Place extends StatelessWidget {
  const _Place({
    required this.name,
    required this.here,
    required this.aside,
    required this.narrow,
    required this.onPress,
    this.focusNode,
  });
  final PlaceName name;
  final bool here;
  final bool aside;

  /// Only its picture fits. Its name is still read aloud.
  final bool narrow;
  final VoidCallback onPress;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final size = aside ? Sizes.menuSideIcon : Sizes.menuIcon;
    const radius = BorderRadius.all(Radius.circular(Sizes.placeRadius));
    final picture = CustomPaint(size: Size.square(size), painter: _PlacePainter(name));
    Widget figure(int waiting) => Stack(
      clipBehavior: Clip.none,
      children: [
        if (here && !aside)
          Positioned(
            top: -3,
            bottom: -3,
            left: narrow ? -5 : -15,
            right: narrow ? -5 : -15,
            child: DecoratedBox(
              decoration: BoxDecoration(color: color.placeMarkBottom, borderRadius: radius),
            ),
          ),
        picture,
        if (waiting > 0) Positioned(top: -6, left: size - 4, child: _Count(waiting)),
      ],
    );
    Widget button(int waiting) => Press(
      onPress: onPress,
      focusNode: focusNode,
      label: waiting > 0 ? '${name.word}, ${t.places.waiting(waiting)}' : name.word,
      selected: here,
      dim: !name.exists,
      radius: radius,
      color: here && aside ? color.placeMarkSide : null,
      focusColor: color.focusTop,
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: aside ? Sizes.placeHeight : placeHeight(context, narrow)),
        child: Padding(
          padding: EdgeInsets.fromLTRB(1, 8, 1, narrow ? 8 : (aside ? 0 : 3)),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            spacing: 3,
            children: [
              figure(waiting),
              if (!narrow)
                // None is cut, however large its letters are.
                FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    name.word,
                    maxLines: 1,
                    style: TextStyles.place.copyWith(color: here ? color.topText : color.place),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    if (name != PlaceName.bots) return button(0);
    return Select((state) => groupsOf(state).waiting.length, builder: (context, waiting, _) => button(waiting));
  }
}

/// How many rows need the owner. The place itself says it aloud.
class _Count extends StatelessWidget {
  const _Count(this.waiting);
  final int waiting;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.fold.color.countBackground,
      borderRadius: const BorderRadius.all(Radius.circular(9)),
    ),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minWidth: 18),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 5),
        child: Text(
          waiting > 99 ? '99+' : '$waiting',
          textAlign: TextAlign.center,
          // Beside a picture that does not grow with the letters.
          textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3),
          style: TextStyles.count.copyWith(color: context.fold.color.countText),
        ),
      ),
    ),
  );
}

/// The plus: at the foot, or at the end of the bar over the list. What it opens is the thread's that
/// writes the menu of what to make; until then it says so.
class PlusButton extends StatefulWidget {
  const PlusButton({required this.width, required this.height, super.key});
  final double width;
  final double height;

  @override
  State<PlusButton> createState() => _PlusButtonState();
}

/// What the plus button can make here. With no bot there is one thing to make, and it goes there.
typedef _Makes = ({bool bots, bool channels, bool first});

class _PlusButtonState extends State<PlusButton> {
  final _node = FocusNode(debugLabel: 'the plus button');

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  void _go(AppRoute to) => RouterScope.of(context).go(to, beside: context.shellWidth.beside);

  void _press(_Makes makes) {
    if (!makes.bots && !makes.channels) return sayMissing(context, t.places.newRequest);
    if (makes.first) return _go(FixedRoute.newBot);
    final menu = MenuLayer.of(context);
    VoidCallback later(String name) => () {
      menu.close();
      sayMissing(context, name);
    };
    menu.open(
      opener: _node,
      label: t.create.label,
      over: !context.shellWidth.placesAside,
      rows: (_) => SheetRows.bare(
        children: [
          MenuRow(
            icon: Pic.letter,
            name: t.create.request.name,
            says: t.create.request.says,
            off: true,
            onPress: later(t.create.request.name),
          ),
          MenuRow(
            icon: Pic.bot,
            name: t.create.bot.name,
            says: t.create.bot.says,
            off: !makes.bots,
            onPress: makes.bots ? () => _go(FixedRoute.newBot) : later(t.create.bot.name),
          ),
          MenuRow(
            icon: Pic.talk,
            name: t.create.channel.name,
            says: t.create.channel.says,
            off: !makes.channels,
            onPress: makes.channels ? () => _go(FixedRoute.newChannel) : later(t.create.channel.name),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => Select(
    (state) => (bots: canMakeBots(state), channels: canMakeChannels(state), first: hasNoBotYet(state)),
    builder: (context, makes, _) => Press(
      onPress: () => _press(makes),
      label: !makes.bots && !makes.channels
          ? t.places.newRequest
          : makes.first
          ? t.create.bot.name
          : t.create.open,
      dim: !makes.bots && !makes.channels,
      focusNode: _node,
      color: context.fold.color.newBackground,
      radius: const BorderRadius.all(Radius.circular(12)),
      focusColor: context.fold.color.focusTop,
      focusOutside: true,
      child: SizedBox(
        width: widget.width,
        height: widget.height,
        child: Center(child: PicIcon(Pic.plus, size: 22, stroke: 2.1, color: context.fold.color.newSign)),
      ),
    ),
  );
}

/// The mark of the app: the bots' own.
class Mark extends StatelessWidget {
  const Mark({required this.size, super.key});
  final double size;

  @override
  Widget build(BuildContext context) =>
      CustomPaint(size: Size.square(size), painter: const _PlacePainter(PlaceName.bots));
}

/// Paper cut-outs on a 32 grid: the paper, its light fold, the dark sheet behind, and what is drawn in
/// ink.
class _PlacePainter extends CustomPainter {
  const _PlacePainter(this.name);
  final PlaceName name;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 32);
    final paper = botColors[name.paint.index];
    final light = Color.lerp(const Color(0xFFFFFFFF), paper, 0.45)!;
    final dark = Color.lerp(SignColors.ink, paper, 0.72)!;
    void fill(String d, Color color) => canvas.drawPath(svgPath(d), Paint()..color = color);
    void edged(String d, Color color) => canvas
      ..drawPath(svgPath(d), Paint()..color = color)
      ..drawPath(
        svgPath(d),
        Paint()
          ..color = color
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2
          ..strokeJoin = StrokeJoin.round,
      );
    void ink(String d, double width) => canvas.drawPath(
      svgPath(d),
      Paint()
        ..color = SignColors.ink
        ..style = PaintingStyle.stroke
        ..strokeWidth = width
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
    void dot(double radius, Color color) => canvas.drawCircle(const Offset(16, 16), radius, Paint()..color = color);
    switch (name) {
      case PlaceName.bots:
        fill('M7 3H25Q29 3 29 7V20L20 29H7Q3 29 3 25V7Q3 3 7 3Z', paper);
        fill('M29 20H23Q20 20 20 23V29Z', light);
        fill(
          'M8.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0zM17.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0z',
          SignColors.ink,
        );
        ink('M12.5 20Q15 22.4 17.5 20', 2);
      case PlaceName.tasks:
        fill('M9 1.5L29 5.5L25 28L5 24Z', dark);
        fill('M4 5H27V21L19 29H4Z', paper);
        fill('M27 21H21.5Q19 21 19 23.5V29Z', light);
        ink('M9.5 15.5L13.7 19.7L21 10.8', 3.4);
      case PlaceName.routines:
        dot(13.5, paper);
        fill('M16 2.5A13.5 13.5 0 0 1 29.5 16H19Q16 16 16 13Z', light);
        ink('M16 8.5V16L10.8 20', 3);
      case PlaceName.library:
        fill('M3 5H11V29H3Z', paper);
        fill('M12 10H18.5V29H12Z', light);
        fill('M19.3 6.6L25.6 4.6L31 27L24.4 29Z', dark);
        ink('M5.6 10H8.4M14 15H16.5M22.6 11L25 10.3', 2.2);
      case PlaceName.settings:
        edged(_gearBehind, dark);
        edged(_gear, paper);
        dot(6.6, light);
        dot(3.1, SignColors.ink);
    }
  }

  @override
  bool shouldRepaint(_PlacePainter old) => old.name != name;
}

final _gear = _wheel(0);
final _gearBehind = _wheel(22.5);

/// A wheel of eight teeth, turned by [turn] degrees.
String _wheel(double turn) {
  final corners = [
    for (var tooth = 0; tooth < 8; tooth++)
      for (final (aside, radius) in const [(-0.31, 9.6), (-0.19, 13.2), (0.19, 13.2), (0.31, 9.6)])
        (((tooth * 45 + turn) * pi) / 180 + aside, radius),
  ];
  String at(double n) => n.toStringAsFixed(2);
  return 'M${corners.map((c) => '${at(16 + c.$2 * sin(c.$1))} ${at(16 - c.$2 * cos(c.$1))}').join('L')}Z';
}

/// Where a press on a place goes, with the app at [route].
extension GoToPlace on AppRouter {
  void toBots({required bool beside}) {
    if (value == FixedRoute.settings) {
      up();
    } else if (value.isSettings) {
      go(FixedRoute.home, beside: beside);
    }
  }

  void toSettings({required bool beside}) {
    if (value != FixedRoute.settings) go(FixedRoute.settings, beside: beside);
  }
}
