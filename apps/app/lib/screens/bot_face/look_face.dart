import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../ui/avatar.dart';

/// A look as the faces are drawn now: the parts of the first set are what each came to be, and one that this build does
/// not know is the plainest there is, the same for every bot.
///
/// STAND-IN for `upgradeLook` of `packages/foldies`, with its table.
typedef DrawnLook = ({
  ShapeKnown shape,
  BotColorKnown color,
  EyesKnown eyes,
  MouthKnown mouth,
  CheekKnown cheek,
  TemperamentKnown temperament,
});

DrawnLook drawnParts(Look look) => (
  shape: switch (look.shape) {
    ShapeKnown.sprout => ShapeKnown.drop,
    ShapeKnown.cat => ShapeKnown.ears,
    ShapeKnown.wave => ShapeKnown.arch,
    ShapeKnown.flame => ShapeKnown.kite,
    ShapeKnown.clover => ShapeKnown.pebble,
    ShapeKnown.bolt => ShapeKnown.tent,
    ShapeKnown.curl => ShapeKnown.sheet,
    final ShapeKnown now => now,
    _ => ShapeKnown.drop,
  },
  color: switch (look.color) {
    final BotColorKnown now => now,
    _ => BotColorKnown.sand,
  },
  eyes: switch (look.eyes) {
    EyesKnown.sparkle || EyesKnown.star => EyesKnown.round,
    EyesKnown.seed => EyesKnown.oval,
    final EyesKnown now => now,
    _ => EyesKnown.oval,
  },
  mouth: switch (look.mouth) {
    MouthKnown.double => MouthKnown.smile,
    final MouthKnown now => now,
    _ => MouthKnown.none,
  },
  cheek: switch (look.cheek) {
    CheekKnown.dashes || CheekKnown.heart => CheekKnown.plain,
    CheekKnown.freckles => CheekKnown.spot,
    final CheekKnown now => now,
    _ => CheekKnown.plain,
  },
  temperament: switch (look.temperament) {
    final TemperamentKnown now => now,
    _ => TemperamentKnown.calm,
  },
);

/// [look] with some of its parts others.
Look lookWith(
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

/// The face of a bot that is not there yet, or not as it is drawn here.
///
/// STAND-IN: [Avatar] takes a bot and not a look, so one is made up for it.
class LookFace extends StatelessWidget {
  const LookFace(this.look, {required this.size, this.activity = BotActivityKnown.idle, this.still = false, super.key});
  final Look look;
  final double size;
  final BotActivity activity;
  final bool still;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: Avatar(
      Bot(botId: const BotId('no-bot'), name: '', role: '', look: look, pinned: false, activity: activity),
      size: size,
      still: still,
    ),
  );
}
