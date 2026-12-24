import '../generated/keys.g.dart';
import 'motion_types.dart';

double _cubic(double u, double a, double b) =>
    3 * (1 - u) * (1 - u) * u * a + 3 * (1 - u) * u * u * b + u * u * u;

double _curve(Ease ease, double t) {
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  var lo = 0.0;
  var hi = 1.0;
  var u = t;
  for (var i = 0; i < 22; i++) {
    u = (lo + hi) / 2;
    if (_cubic(u, ease.x1, ease.x2) < t) {
      lo = u;
    } else {
      hi = u;
    }
  }
  return _cubic(u, ease.y1, ease.y2);
}

/// The value of a track at time [t] in ms.
double sampleNumber(NumberTrack track, double t) {
  final at = track.at;
  final values = track.values;
  if (t <= at[0]) return values[0];
  for (var i = 1; i < at.length; i++) {
    if (t < at[i]) {
      final a = values[i - 1];
      final b = values[i];
      if (a == b) return a;
      return a + (b - a) * _curve(track.eases[i], (t - at[i - 1]) / (at[i] - at[i - 1]));
    }
  }
  return values[values.length - 1];
}

/// The eyes a track draws at time [t], or null while it leaves them to the state.
EyeShape? sampleShape(ShapeTrack track, double t) {
  EyeShape? value;
  for (var i = 0; i < track.at.length; i++) {
    if (t >= track.at[i]) value = track.shapes[i];
  }
  return value;
}

/// For how many ms from [t] a track that repeats every [period] keeps the value it has at [t].
/// 0 while it moves, infinity when it never does.
double holdsFor(NumberTrack track, double t, double period) {
  final at = track.at;
  final values = track.values;
  for (var i = 1; i < at.length; i++) {
    if (at[i] > t && values[i] != values[i - 1]) return at[i - 1] > t ? at[i - 1] - t : 0;
  }
  if (values[0] != values[values.length - 1]) return period - t;
  for (var i = 1; i < at.length; i++) {
    if (values[i] != values[i - 1]) return period - t + at[i - 1];
  }
  return double.infinity;
}
