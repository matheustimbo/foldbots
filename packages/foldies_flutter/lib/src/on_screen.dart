import 'package:flutter/rendering.dart';

/// Whether any of [box] would show if a frame were painted now: every ancestor paints its child,
/// and no clip or edge of the screen leaves all of it out. What covers it from above is not seen.
bool isOnScreen(RenderBox box) {
  if (!box.attached || !box.hasSize) return false;
  var rect = Offset.zero & box.size;
  RenderObject child = box;
  final transform = Matrix4.identity();
  for (var parent = child.parent; parent != null; child = parent, parent = parent.parent) {
    if (!parent.paintsChild(child)) return false;
    if (parent is RenderView) return rect.overlaps(Offset.zero & parent.size);
    transform.setIdentity();
    parent.applyPaintTransform(child, transform);
    final shift = MatrixUtils.getAsTranslation(transform);
    rect = shift == null ? MatrixUtils.transformRect(transform, rect) : rect.shift(shift);
    final clip = parent.describeApproximatePaintClip(child);
    if (clip == null) continue;
    if (!rect.overlaps(clip)) return false;
    rect = rect.intersect(clip);
  }
  return true;
}
