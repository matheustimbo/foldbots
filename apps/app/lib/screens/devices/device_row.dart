import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/act_face.dart';
import '../../ui/card.dart';
import '../../ui/plate.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'facts.dart';
import 'lines.dart';
import 'removing.dart';

/// One device of the list, and what opens under it. It listens to the state by itself: what changes of one device builds
/// one row again.
class DeviceRow extends StatefulWidget {
  const DeviceRow({
    required this.place,
    required this.isFirst,
    required this.isNarrow,
    required this.isOpen,
    required this.onToggle,
    required this.focusNode,
    required this.removing,
    required this.onRemove,
    super.key,
  });

  final RowPlace place;
  final bool isFirst;

  /// There is little room beside the name: when it was last seen goes under it, so no word is broken.
  final bool isNarrow;
  final bool isOpen;
  final VoidCallback onToggle;
  final FocusNode focusNode;
  final Removing removing;
  final void Function(DeviceFactsOf device) onRemove;

  @override
  State<DeviceRow> createState() => _DeviceRowState();
}

class _DeviceRowState extends State<DeviceRow> {
  @override
  void initState() {
    super.initState();
    if (widget.isOpen) _reveal();
  }

  @override
  void didUpdateWidget(DeviceRow old) {
    super.didUpdateWidget(old);
    if (widget.isOpen && !old.isOpen) _reveal();
  }

  void _reveal() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) reveal(context);
  });

  @override
  Widget build(BuildContext context) {
    final DeviceRow(:place, :isFirst, :isNarrow, :isOpen, :onToggle, :focusNode, :removing, :onRemove) = widget;
    final clientId = place.clientId;
    final start = place.level * levelStep;
    return Select(
      (state) => (factsOf(state)[clientId], isFresh(state, clientId)),
      builder: (context, value, _) {
        final (device, isNew) = value;
        // It left, and the list goes on without it in the same frame.
        if (device == null) return const SizedBox.shrink();
        final color = context.fold.color;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            TreeLines(
              place,
              child: Stack(
                children: [
                  Press(
                    onPress: onToggle,
                    expanded: isOpen,
                    focusNode: focusNode,
                    hoverColor: color.hover,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(minHeight: Sizes.row),
                      child: Padding(
                        padding: EdgeInsets.fromLTRB(8 + start, 7, 12, 7),
                        child: Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Padding(
                              padding: const EdgeInsets.fromLTRB(3, 5, 15, 5),
                              child: ListenableBuilder(
                                listenable: removing,
                                builder: (context, _) => Plate(picOf(device.name), leaving: removing.armed == clientId),
                              ),
                            ),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  DeviceName(device.name),
                                  Now((context, now) => DeviceHint(device, now: now, drawn: place.drawn)),
                                  if (isNarrow) DeviceEnd(device, isNew: isNew, removing: removing, isUnder: true),
                                ],
                              ),
                            ),
                            if (!isNarrow) DeviceEnd(device, isNew: isNew, removing: removing),
                          ],
                        ),
                      ),
                    ),
                  ),
                  if (!isFirst)
                    Positioned(
                      top: 0,
                      left: 62 + start,
                      right: 12,
                      child: ColoredBox(
                        color: color.divider,
                        child: const SizedBox(height: Sizes.border),
                      ),
                    ),
                ],
              ),
            ),
            if (isOpen)
              TreeLines(
                place,
                under: true,
                child: _Detail(device, start: start, removing: removing, onRemove: () => onRemove(device)),
              ),
          ],
        );
      },
    );
  }
}

class DeviceName extends StatelessWidget {
  const DeviceName(this.name, {super.key});
  final String name;

  @override
  Widget build(BuildContext context) => Said(name, style: TextStyles.strong);
}

/// When it came in, and by whom.
class DeviceHint extends StatelessWidget {
  const DeviceHint(this.device, {required this.now, required this.drawn, super.key});
  final DeviceFactsOf device;
  final DateTime now;
  final bool drawn;

  @override
  Widget build(BuildContext context) {
    final says = cameInText(device, now, drawn: drawn);
    final author = device.author;
    return Text(
      says,
      style: TextStyles.hint.copyWith(color: context.fold.color.hint),
      // To a screen reader, words say what the line does.
      semanticsLabel: author != null && drawn ? '$says${t.devices.alsoBy(isolate(author))}' : null,
    );
  }
}

/// What the row ends with: whether it is about to go, is this one, or is new, and when it was last seen.
class DeviceEnd extends StatelessWidget {
  const DeviceEnd(this.device, {required this.isNew, required this.removing, this.isUnder = false, super.key});
  final DeviceFactsOf device;
  final bool isNew;
  final Removing removing;

  /// Under the name, and not beside it.
  final bool isUnder;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final seen = Now(
      (context, now) => Text(seenAs(device.lastSeenAt, now), style: TextStyles.note.copyWith(color: color.faint)),
    );
    return ListenableBuilder(
      listenable: removing,
      child: seen,
      builder: (context, seen) {
        final mark = removing.armed == device.clientId
            ? (t.devices.leaving, color.stoppedTalk)
            : device.isThis
            ? (t.devices.thisOne, color.text)
            : isNew
            ? (t.devices.fresh, color.question)
            : null;
        final children = [
          if (mark case (final says, final color)) Text(says, style: TextStyles.noteStrong.copyWith(color: color)),
          seen!,
        ];
        if (isUnder) return Column(crossAxisAlignment: CrossAxisAlignment.start, children: children);
        return ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 44),
          child: Padding(
            padding: const EdgeInsets.only(left: 10),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.end,
              crossAxisAlignment: CrossAxisAlignment.end,
              children: children,
            ),
          ),
        );
      },
    );
  }
}

class _Detail extends StatelessWidget {
  const _Detail(this.device, {required this.start, required this.removing, required this.onRemove});
  final DeviceFactsOf device;
  final double start;
  final Removing removing;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final isWide = context.shellWidth.placesAside;
    return Padding(
      padding: EdgeInsets.fromLTRB(isWide ? 62 + start : 10, 0, isWide ? 12 : 10, 12),
      child: DecoratedBox(
        decoration: BoxDecoration(color: color.hover, borderRadius: const BorderRadius.all(Radius.circular(12))),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 14),
          child: DefaultTextStyle.merge(
            style: TextStyles.hint,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                DeviceFacts(device),
                const SizedBox(height: 10),
                DashedLine(color.line),
                const SizedBox(height: 14),
                Text(device.effect),
                Select(
                  (state) => switch (state.removals[device.clientId]) {
                    Failed(:final reason) => reason,
                    _ => null,
                  },
                  builder: (context, why, _) => Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (why != null) ...[const SizedBox(height: 11), Trouble(t.devices.nothingRemoved(whyNot(why)))],
                      const SizedBox(height: 13),
                      RemoveButton(
                        key: const ValueKey('remove'),
                        clientId: device.clientId,
                        about: '${device.clientId.value} ${device.name} ${device.effect}',
                        removing: removing,
                        onRemove: onRemove,
                        says: why == null ? t.devices.remove : t.devices.tryAgain,
                        asks: t.devices.confirm,
                        of: device.isThis ? ' ${t.devices.thisToo}' : '',
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// What the page knows of a device, one fact a line.
class DeviceFacts extends StatelessWidget {
  const DeviceFacts(this.device, {super.key});
  final DeviceFactsOf device;

  @override
  Widget build(BuildContext context) => Now((context, now) {
    final by = device.author;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Fact(
          t.devices.author,
          by ?? (device.authorRemoved ? t.devices.removedAuthor : t.devices.noAuthor),
          isName: by != null,
        ),
        if (device.letIn case final letIn?) _Fact(t.devices.letIn, letIn),
        _Fact(t.devices.added, addedAt(device.addedAt, now)),
        _Fact(t.devices.lastSeen, lastSeen(device.lastSeenAt, now) ?? t.time.now),
      ],
    );
  });
}

class _Fact extends StatelessWidget {
  const _Fact(this.name, this.says, {this.isName = false});
  final String name;
  final String says;
  final bool isName;

  @override
  Widget build(BuildContext context) {
    final label = Text(name, style: TextStyle(color: context.talk.support));
    // In a large font there is no room for both in one line.
    final isStacked = isNarrow(context, MediaQuery.widthOf(context));
    final align = isStacked ? TextAlign.start : TextAlign.end;
    final value = isName
        ? Align(
            alignment: isStacked ? AlignmentDirectional.topStart : AlignmentDirectional.topEnd,
            heightFactor: 1,
            child: Said(says),
          )
        : Text(says, textAlign: align);
    return MergeSemantics(
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 3),
        child: isStacked
            ? Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [label, value])
            : Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 14,
                children: [
                  label,
                  Expanded(child: value),
                ],
              ),
      ),
    );
  }
}
