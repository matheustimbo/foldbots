import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/display.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../ui/press.dart';
import '../../ui/toast.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'after_card.dart';
import 'device_row.dart';
import 'facts.dart';
import 'open_device.dart';
import 'removing.dart';
import 'time_left.dart';

/// The owner's devices: who may open the app, by when each was used or under who let it in. One opens in its place, and
/// leaves from there. After a removal, a card shows who had come in by the one that left. `Devices.tsx`.
class DevicesScreen extends StatefulWidget {
  const DevicesScreen({super.key});

  @override
  State<DevicesScreen> createState() => _DevicesScreenState();
}

class _DevicesScreenState extends State<DevicesScreen> {
  /// The name the React app keeps it under, so that a browser with a choice made there keeps it here.
  static const _orderKey = 'foldbots.deviceOrder';

  final _removing = Removing();
  final _scroll = ScrollController();

  /// What is in the list, for the focus when the button that had it goes with its device.
  final _content = FocusNode(debugLabel: 'the devices', skipTraversal: true);
  final _rows = <ClientId, FocusNode>{};

  /// The devices the owner removed here, until they leave the list. `more`: there were others to look at.
  final _leaving = <({ClientId clientId, String name, bool more})>[];

  /// The card is there because of a removal of now, and takes the focus.
  bool _isCardNew = false;

  late final AppRouter _router = RouterScope.of(context);
  late final ValueNotifier<ClientId?> _open = openDeviceOf(_router);
  late DeviceOrder _order = ThisDevice.of(context).read(_orderKey) == DeviceOrder.author.name
      ? DeviceOrder.author
      : DeviceOrder.use;
  Shown? _shown;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown = ClientScope.of(context);
    if (identical(shown, _shown)) return;
    _shown?.removeListener(_changed);
    _shown = shown..addListener(_changed);
    _changed();
  }

  @override
  void dispose() {
    _shown?.removeListener(_changed);
    // One that is open stays so while the owner makes a link, and not for the next time they come.
    if (_router.value != FixedRoute.addDevice) _open.value = null;
    for (final node in _rows.values) {
      node.dispose();
    }
    _content.dispose();
    _scroll.dispose();
    _removing.dispose();
    super.dispose();
  }

  void _changed() {
    final state = _shown!.state;
    final devices = state.devices;
    if (devices == null) return _afterFrame(_router.upToParent);
    if (_leaving.isEmpty) return;
    final gone = [
      for (final each in _leaving)
        if (!devices.any((d) => d.clientId == each.clientId)) each,
    ];
    if (gone.isEmpty) return;
    _leaving.removeWhere(gone.contains);
    if (layoutOf(state, _order)!.hasCard) {
      setState(() => _isCardNew = true);
      _afterFrame(() => _scroll.jumpTo(0));
      return;
    }
    final name = isolate(gone.last.name);
    Toaster.of(context).say(gone.last.more ? t.devices.leftWithNobody(name) : t.devices.left(name));
    _content.requestFocus();
  }

  void _afterFrame(VoidCallback act) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) act();
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  void _remove(DeviceFactsOf device) {
    final hasCard = layoutOf(_shown!.state, _order)?.hasCard ?? false;
    _leaving.add((clientId: device.clientId, name: device.name, more: hasCard));
    // The button goes now, and must not take the way back with it.
    _content.requestFocus();
  }

  void _keep() {
    _removing.stop();
    _shown!.client.keepRest();
    _content.requestFocus();
  }

  void _toggle(ClientId clientId) {
    _removing.stop();
    final open = _open.value;
    if (open != null) _shown!.client.forgetRemoval(open);
    _open.value = open == clientId ? null : clientId;
  }

  void _choose(DeviceOrder order) {
    if (order == _order) return;
    _removing.stop();
    ThisDevice.of(context).keep(_orderKey, order.name);
    setState(() => _order = order);
  }

  /// A question that is open takes Escape before this does, and the device's own back leaves the page.
  KeyEventResult _key(FocusNode _, KeyEvent event) {
    final open = _open.value;
    if (event is! KeyDownEvent || event.logicalKey != LogicalKeyboardKey.escape || !_isListed(open)) {
      return KeyEventResult.ignored;
    }
    _rows[open]?.requestFocus();
    _toggle(open!);
    return KeyEventResult.handled;
  }

  bool _isListed(ClientId? clientId) =>
      layoutOf(_shown!.state, _order)?.rows.any((row) => row.clientId == clientId) ?? false;

  void _add() {
    _shown!.client.askForLink();
    _router.go(FixedRoute.addDevice, beside: context.shellWidth.beside);
  }

  @override
  Widget build(BuildContext context) {
    final width = context.shellWidth;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: _key,
      child: Select(
        (state) => layoutOf(state, _order),
        builder: (context, layout, _) {
          // The page goes to the settings after this frame.
          if (layout == null) return ColoredBox(color: context.talk.background, child: const SizedBox.expand());
          final add = _AddButton(onPress: _add, inHeader: width.placesAside);
          return PageFrame(
            title: t.devices.title,
            under: layout.count > 1 ? t.settings.canOpen(layout.count) : t.devices.onlyThis,
            back: t.devices.back,
            onBack: width.beside ? null : _router.up,
            aside: width.placesAside ? add : null,
            foot: width.placesAside ? null : add,
            scroll: _scroll,
            child: Focus(
              focusNode: _content,
              child: LayoutBuilder(builder: (context, room) => _page(context, layout, room.maxWidth)),
            ),
          );
        },
      ),
    );
  }

  Widget _page(BuildContext context, DevicesLayout layout, double width) {
    final isNarrow = width <= MediaQuery.textScalerOf(context).scale(34) * 10;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (layout.hasCard) ...[
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
            child: AfterCard(
              // Each removal is a card of its own, which is read from its start.
              key: ValueKey(layout.gone.length),
              gone: layout.gone,
              left: layout.left,
              focused: _isCardNew,
              removing: _removing,
              onRemove: _remove,
              onKeep: _keep,
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(22, 18, 22, 10),
            child: Semantics(
              header: true,
              child: Text(t.devices.others, style: TextStyles.group.copyWith(color: context.talk.support)),
            ),
          ),
        ],
        if (!layout.hasCard && layout.count < 2)
          Padding(
            padding: const EdgeInsets.fromLTRB(22, 0, 22, 11),
            child: Text(t.devices.addAnother, style: TextStyles.hint.copyWith(color: context.talk.support)),
          ),
        if (layout.count > 1) _OrderChoice(order: _order, isNarrow: isNarrow, onChoose: _choose),
        Semantics(
          container: true,
          explicitChildNodes: true,
          label: t.devices.list,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(Sizes.sheetMargin, 0, Sizes.sheetMargin, 10),
            child: ClipRRect(
              borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetRadius)),
              child: ColoredBox(
                color: context.fold.color.sheet,
                child: ValueListenableBuilder(
                  valueListenable: _open,
                  builder: (context, open, _) => Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final (i, place) in layout.rows.indexed)
                        DeviceRow(
                          key: ValueKey(place.clientId),
                          place: place,
                          isFirst: i == 0,
                          isNarrow: isNarrow,
                          isOpen: open == place.clientId,
                          onToggle: () => _toggle(place.clientId),
                          focusNode: _rows[place.clientId] ??= FocusNode(debugLabel: 'the row of a device'),
                          removing: _removing,
                          onRemove: _remove,
                        ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

/// By when each was used, or under who let it in.
class _OrderChoice extends StatelessWidget {
  const _OrderChoice({required this.order, required this.isNarrow, required this.onChoose});
  final DeviceOrder order;
  final bool isNarrow;
  final void Function(DeviceOrder order) onChoose;

  static const _gap = 3.0;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final isWide = context.shellWidth.placesAside && !isNarrow;
    Widget choice(DeviceOrder each, String says) {
      final isChosen = each == order;
      return Press(
        onPress: () => onChoose(each),
        selected: isChosen,
        radius: const BorderRadius.all(Radius.circular(11)),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: isChosen ? talk.answer : null,
            borderRadius: const BorderRadius.all(Radius.circular(11)),
            border: isChosen ? Border.all(color: color.line, width: 1.5) : null,
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: Sizes.touch),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4),
              child: Center(
                heightFactor: 1,
                child: Text(
                  says,
                  style: TextStyles.choice.copyWith(color: isChosen ? talk.answerText : talk.support),
                  textAlign: TextAlign.center,
                ),
              ),
            ),
          ),
        ),
      );
    }

    return Align(
      alignment: AlignmentDirectional.centerStart,
      heightFactor: 1,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(10, 2, 10, 10),
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: t.devices.order,
          child: DecoratedBox(
            decoration: BoxDecoration(color: color.sheet, borderRadius: const BorderRadius.all(Radius.circular(14))),
            child: SizedBox(
              width: isWide ? 2 * (_gap + 176) + _gap : null,
              child: Padding(
                padding: const EdgeInsets.all(_gap),
                child: IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: _gap,
                    children: [
                      Expanded(flex: 10, child: choice(DeviceOrder.use, t.devices.byUse)),
                      Expanded(flex: isNarrow ? 12 : 10, child: choice(DeviceOrder.author, t.devices.byAuthor)),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Adds a device, or goes back to the link that is open.
class _AddButton extends StatelessWidget {
  const _AddButton({required this.onPress, required this.inHeader});
  final VoidCallback onPress;
  final bool inHeader;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    const radius = BorderRadius.all(Radius.circular(12));
    final button = Press(
      onPress: onPress,
      color: talk.strong,
      radius: radius,
      focusOutside: true,
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: inHeader ? Sizes.touch : 50),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 4),
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            child: Select(
              (state) => switch (state.link) {
                LinkOpen(:final endsAt) => endsAt,
                _ => null,
              },
              builder: (context, endsAt, _) => SecondsLeft(
                until: endsAt,
                builder: (context, seconds) => Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 9,
                  children: [
                    seconds == null
                        ? PicIcon(Pic.plus, size: 21, stroke: 2.4, color: talk.strongText)
                        : TimeRing(seconds: seconds, color: talk.strongText),
                    Flexible(
                      child: Text(
                        seconds == null ? t.devices.add : '${t.devices.seeLink} ${minutesLeft(seconds)}',
                        style: TextStyles.strong.copyWith(
                          color: talk.strongText,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                        textAlign: TextAlign.center,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    // In a large font its words go to a second line, and leave room for the title.
    return inHeader ? ConstrainedBox(constraints: const BoxConstraints(maxWidth: 260), child: button) : button;
  }
}
