import '../generated/keys.g.dart';
import '../generated/look.g.dart';

/// Values per channel, as pairs of a [Channel] and a number.
typedef Pose = List<(int channel, double value)>;

/// One channel's keys over time. Between two keys the value follows the arriving key's curve.
class NumberTrack {
  const NumberTrack(
    this.channel,
    this.at,
    this.values,
    this.eases, {
    this.fixed = false,
    this.minSize = 0,
  });

  final int channel;
  final List<double> at;
  final List<double> values;
  final List<Ease> eases;

  /// Not scaled by the amplitude.
  final bool fixed;

  /// Avatars smaller than this, in px, skip the track.
  final double minSize;
}

/// The eyes over time: each value holds until the next key, and null hands them back to the state.
class ShapeTrack {
  const ShapeTrack(this.at, this.shapes);

  final List<double> at;
  final List<EyeShape?> shapes;
}

/// What plays together, with the time of its last key.
class Tracks {
  const Tracks(this.end, {this.numbers = const [], this.shapes = const []});

  final double end;
  final List<NumberTrack> numbers;
  final List<ShapeTrack> shapes;
}

class Cycle {
  const Cycle({required this.period, this.reducedFrame = 0, required this.tracks});

  final double period;
  final double reducedFrame;
  final List<NumberTrack> tracks;
}

class ReducedPose {
  const ReducedPose({required this.pose, this.eyes, this.duration});

  final Pose pose;
  final EyeShape? eyes;
  final double? duration;
}

class StateDef {
  const StateDef({
    required this.pose,
    required this.eyes,
    required this.mouth,
    required this.fold,
    required this.cycle,
    required this.entry,
  });

  final Pose pose;
  final EyeShape eyes;

  /// Drawn over the look's own mouth, or null.
  final FoldieMouth? mouth;
  final FoldColor fold;
  final Cycle? cycle;
  final Tracks? entry;
}

class ReactionDef {
  const ReactionDef({
    required this.duration,
    required this.cooldown,
    required this.tracks,
    required this.reduced,
    this.distance,
  });

  final double duration;
  final double cooldown;
  final Tracks tracks;
  final ReducedPose? reduced;
  final double? distance;
}

class ModifierDef {
  const ModifierDef({
    required this.pose,
    required this.eyes,
    required this.cycle,
    required this.enter,
    required this.leave,
    required this.reduced,
    this.onlyIn,
    this.fixedGaze,
    this.silencesStateCycle = false,
    this.statePace,
  });

  final Pose pose;
  final EyeShape? eyes;
  final Cycle? cycle;
  final double enter;
  final double leave;
  final ReducedPose reduced;
  final FoldieState? onlyIn;
  final (double, double)? fixedGaze;
  final bool silencesStateCycle;
  final double? statePace;
}

class TemperamentDef {
  const TemperamentDef({
    required this.amp,
    required this.pace,
    required this.spring,
    required this.tapsToDizzy,
    required this.lean,
    required this.patience,
    required this.reactions,
    required this.modifiers,
  });

  final double amp;
  final double pace;
  final double spring;
  final int tapsToDizzy;
  final double lean;
  final double patience;

  /// What this temperament plays in place of a reaction or a modifier.
  final Map<FoldieReaction, FoldieReaction> reactions;
  final Map<FoldieModifier, FoldieModifier> modifiers;
}
