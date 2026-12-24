import 'dart:ui';

final _known = <String, Path>{};

/// The path that [d] writes, in the commands this app's drawings use. The same object for the same text:
/// it is parsed once.
Path svgPath(String d) => _known[d] ??= _parse(d);

final _token = RegExp(r'[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)');

Path _parse(String d) {
  final tokens = [for (final match in _token.allMatches(d)) match[0]!];
  final path = Path();
  var at = 0;
  double number() => double.parse(tokens[at++]);
  var (x, y) = (0.0, 0.0);
  var (startX, startY) = (0.0, 0.0);
  var command = '';
  while (at < tokens.length) {
    if (RegExp('[A-Za-z]').hasMatch(tokens[at])) command = tokens[at++];
    final relative = command == command.toLowerCase();
    final (fromX, fromY) = relative ? (x, y) : (0.0, 0.0);
    switch (command.toUpperCase()) {
      case 'M':
        (x, y) = (startX, startY) = (fromX + number(), fromY + number());
        path.moveTo(x, y);
        command = relative ? 'l' : 'L'; // What follows with no letter of its own is a line.
      case 'L':
        (x, y) = (fromX + number(), fromY + number());
        path.lineTo(x, y);
      case 'H':
        x = fromX + number();
        path.lineTo(x, y);
      case 'V':
        y = fromY + number();
        path.lineTo(x, y);
      case 'Q':
        final (cx, cy) = (fromX + number(), fromY + number());
        (x, y) = (fromX + number(), fromY + number());
        path.quadraticBezierTo(cx, cy, x, y);
      case 'C':
        final (ax, ay) = (fromX + number(), fromY + number());
        final (bx, by) = (fromX + number(), fromY + number());
        (x, y) = (fromX + number(), fromY + number());
        path.cubicTo(ax, ay, bx, by, x, y);
      case 'A':
        final radius = Radius.elliptical(number(), number());
        final rotation = number();
        final (large, clockwise) = (number() == 1, number() == 1);
        (x, y) = (fromX + number(), fromY + number());
        path.arcToPoint(Offset(x, y), radius: radius, rotation: rotation, largeArc: large, clockwise: clockwise);
      case 'Z':
        path.close();
        (x, y) = (startX, startY);
      default:
        throw FormatException('a command this parser does not know', d, at);
    }
  }
  return path;
}
