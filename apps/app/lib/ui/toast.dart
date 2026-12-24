import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// Says something in passing, over whatever is on screen: what was just done, or why a press did nothing.
final class Toaster extends ValueNotifier<String?> {
  Toaster() : super(null);

  static const usual = Duration(milliseconds: 3200);
  Timer? _timer;

  void say(String text, {Duration stays = usual}) {
    _timer?.cancel();
    // The same words again are said again.
    if (value == text) value = null;
    value = text;
    _timer = Timer(stays, hush);
  }

  /// A device that is out shows nothing of the space, not even in passing.
  void hush() {
    _timer?.cancel();
    value = null;
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  static Toaster of(BuildContext context) => context.getInheritedWidgetOfExactType<_ToasterScope>()!.toaster;
}

class _ToasterScope extends InheritedWidget {
  const _ToasterScope({required this.toaster, required super.child});
  final Toaster toaster;
  @override
  bool updateShouldNotify(_ToasterScope old) => old.toaster != toaster;
}

/// Where what a [Toaster] says shows, over [child].
class ToastLayer extends StatelessWidget {
  const ToastLayer({required this.toaster, required this.child, super.key});
  final Toaster toaster;
  final Widget child;

  @override
  Widget build(BuildContext context) => _ToasterScope(
    toaster: toaster,
    child: Stack(
      fit: StackFit.expand,
      children: [
        child,
        ValueListenableBuilder(
          valueListenable: toaster,
          builder: (context, text, _) => text == null ? const SizedBox.shrink() : _Toast(text),
        ),
      ],
    ),
  );
}

class _Toast extends StatelessWidget {
  const _Toast(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => IgnorePointer(
    child: Align(
      alignment: Alignment.bottomCenter,
      child: Padding(
        // Over the places, or over a phone's keyboard.
        padding: EdgeInsets.fromLTRB(
          16,
          16,
          16,
          max(84 + MediaQuery.paddingOf(context).bottom, 16 + MediaQuery.viewInsetsOf(context).bottom),
        ),
        child: Semantics(
          liveRegion: true,
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: context.fold.color.toast,
              borderRadius: const BorderRadius.all(Radius.circular(12)),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 11),
              child: Text(
                text,
                textAlign: TextAlign.center,
                style: TextStyles.hintStrong.copyWith(color: context.fold.color.toastText),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
