import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';

/// What the pages remember while the space is open, and the service does not keep: `memory.ts`, and what `App` of the
/// React app holds above the pages. It goes when the device is shut out.
///
/// It holds one of each type. A page writes a class of its own in its folder, and asks for it here:
///
/// ```dart
/// final drafts = PageMemory.of(context).one(Drafts.new);
/// ```
final class PageMemory {
  final _kept = <Type, Object>{};

  /// The [T] that is there, or the one that [make] makes the first time.
  T one<T extends Object>(T Function() make) => (_kept[T] ??= make()) as T;

  static PageMemory of(BuildContext context) => maybeOf(context)!;

  /// Null at the door, where there is no space.
  static PageMemory? maybeOf(BuildContext context) => context.getInheritedWidgetOfExactType<_MemoryScope>()?.memory;
}

/// Gives the memory to what is under it, for as long as it is on screen.
class KeepsMemory extends StatefulWidget {
  const KeepsMemory({required this.child, super.key});
  final Widget child;

  @override
  State<KeepsMemory> createState() => _KeepsMemoryState();
}

class _KeepsMemoryState extends State<KeepsMemory> {
  final _memory = PageMemory();

  @override
  Widget build(BuildContext context) => _MemoryScope(memory: _memory, child: widget.child);
}

class _MemoryScope extends InheritedWidget {
  const _MemoryScope({required this.memory, required super.child});
  final PageMemory memory;

  @override
  bool updateShouldNotify(_MemoryScope old) => old.memory != memory;
}

/// The page on screen, when it has changes that only it knows of. Who leaves it is asked first.
final class UnsavedPage {
  ({
    /// Whether they are lost by going [to] a place, or by closing the app when that is null.
    bool Function(AppRoute? to) loses,

    /// What asks, over everything.
    Widget Function(VoidCallback go, VoidCallback onStay) asks,
  })?
  page;

  static UnsavedPage of(BuildContext context) => PageMemory.of(context).one(UnsavedPage.new);
}

/// The device whose row is open on the page of the devices. What leads to that page from elsewhere sets it first: the
/// strip of a device that came in, a link that was used, the page of the folders.
final class OpenDevice extends ValueNotifier<ClientId?> {
  OpenDevice() : super(null);
  static OpenDevice of(BuildContext context) => PageMemory.of(context).one(OpenDevice.new);
}

/// What the owner typed in a form that keeps it for itself alone, by field, while that form is on screen. A field whose
/// text is in no state of the client and in no other memory tells of it here, or a page that loads itself again takes
/// it: `useTyped`.
final class Typed {
  final texts = <String, String>{};
  bool get isEmpty => texts.values.every(isBlank);
  static Typed of(BuildContext context) => PageMemory.of(context).one(Typed.new);
}
