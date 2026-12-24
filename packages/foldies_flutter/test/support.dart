import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

const bento = FoldieLook(
  shape: FoldieShape.ears,
  paint: FoldiePaint.peach,
  eyes: FoldieEyes.round,
  mouth: FoldieMouth.smile,
  cheek: FoldieCheek.spot,
  temperament: FoldieTemperament.calm,
);

/// A Bento with what most tests do not care about filled in.
Foldie foldie({
  Key? key,
  FoldieLook look = bento,
  FoldieState state = FoldieState.working,
  String name = 'Bento',
  double size = 48,
  Set<FoldieModifier> modifiers = const {},
  FoldieController? controller,
  bool decorative = false,
  bool? still,
  FoldieAttention? attention,
  bool? hovered,
  FoldieGestures? gestures,
}) => Foldie(
  key: key,
  look: look,
  state: state,
  name: name,
  size: size,
  modifiers: modifiers,
  controller: controller,
  decorative: decorative,
  reducedMotion: still,
  attention: attention,
  hovered: hovered,
  gestures: gestures,
);

/// What an app gives every widget, and nothing that moves.
Widget page(Widget child) => Directionality(
  textDirection: TextDirection.ltr,
  child: MediaQuery(
    data: const MediaQueryData(size: Size(800, 600)),
    child: Align(alignment: Alignment.topLeft, child: child),
  ),
);

extension Frames on WidgetTester {
  /// Whether anything asks for another frame.
  bool get moving => binding.hasScheduledFrame;

  /// Lets [time] pass at 60 frames a second and returns how many frames were asked for.
  Future<int> frames(Duration time) async {
    var asked = 0;
    for (var t = Duration.zero; t < time; t += const Duration(microseconds: 16667)) {
      if (moving) asked++;
      await pump(const Duration(microseconds: 16667));
    }
    return asked;
  }

  /// The pixels of the widget that [finder] finds, which must be a repaint boundary, at twice its
  /// size.
  Future<Pixels> pixels(Finder finder) async {
    final boundary = renderObject<RenderRepaintBoundary>(finder);
    return (await runAsync(() async {
      final image = await boundary.toImage(pixelRatio: 2);
      final data = (await image.toByteData())!;
      return Pixels(data, image.width, boundary.size.width);
    }))!;
  }
}

class Pixels {
  Pixels(this.data, this.width, this.size);

  final ByteData data;
  final int width;
  final double size;

  Uint8List get bytes => data.buffer.asUint8List();

  /// How far right the picture's weight is, in units of the drawing box.
  double get middle {
    var sum = 0.0;
    var weight = 0.0;
    for (var i = 0; i < data.lengthInBytes ~/ 4; i++) {
      final alpha = data.getUint8(i * 4 + 3);
      weight += alpha;
      sum += alpha * (i % width);
    }
    return sum / weight / width * 100;
  }

  /// The colour at a point of the 100-unit drawing box.
  ui.Color at(double x, double y) {
    final column = (x / 100 * width).floor();
    final row = (y / 100 * width).floor();
    final offset = (row * width + column) * 4;
    int byte(int i) => data.getUint8(offset + i);
    return ui.Color.fromARGB(byte(3), byte(0), byte(1), byte(2));
  }
}
