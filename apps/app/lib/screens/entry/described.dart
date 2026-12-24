import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// STAND-IN for an argument of `LineField` that says what a page wrote over the field: `aria-describedby`. A screen reader
/// says [by] after the name of the one field in [child]. With null the field speaks for itself, and nothing is mounted
/// anew.
class Described extends SingleChildRenderObjectWidget {
  const Described({required this.by, required super.child, super.key});
  final String? by;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderDescribed(by, Directionality.of(context));

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) =>
      (renderObject as _RenderDescribed).says(by, Directionality.of(context));
}

class _RenderDescribed extends RenderProxyBox {
  _RenderDescribed(this._by, this._direction);
  String? _by;
  TextDirection _direction;

  void says(String? by, TextDirection direction) {
    if (by == _by && direction == _direction) return;
    _by = by;
    _direction = direction;
    markNeedsSemanticsUpdate();
  }

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    if (_by case final by?) {
      config
        ..isSemanticBoundary = true
        ..isMergingSemanticsOfDescendants = true
        ..textDirection = _direction
        ..hint = by;
    }
  }
}
