import 'package:flutter/widgets.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../look/theme_name.dart';
import 'plate.dart';

/// The owner's settings, where the list stands: `Settings.tsx`. Each is a row. What a row opens stands over it on a
/// phone, and beside it with more room.
class SettingsScreen extends StatefulWidget {
  const SettingsScreen({super.key});

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

/// The row that leads to [route], or null for the settings themselves.
FixedRoute? _rowOf(AppRoute? route) => switch (route) {
  FixedRoute.look => FixedRoute.look,
  FixedRoute.devices || FixedRoute.addDevice => FixedRoute.devices,
  _ => null,
};

class _SettingsScreenState extends State<SettingsScreen> {
  late final _router = RouterScope.of(context);
  late AppRoute _here = _router.value;
  final _rows = {
    FixedRoute.devices: FocusNode(debugLabel: 'the row of the devices'),
    FixedRoute.look: FocusNode(debugLabel: 'the row of the look'),
  };

  @override
  void initState() {
    super.initState();
    _router.addListener(_moved);
  }

  @override
  void dispose() {
    _router.removeListener(_moved);
    for (final row in _rows.values) {
      row.dispose();
    }
    super.dispose();
  }

  void _moved() {
    final row = _rows[_rowOf(_router.last)];
    setState(() => _here = _router.value);
    if (_here != FixedRoute.settings || row == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      // It was in what went away, and not on the place that was pressed.
      final focus = FocusManager.instance.primaryFocus;
      if (mounted && (focus == null || focus is FocusScopeNode)) row.requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) {
    void open(FixedRoute route) => _router.go(route, beside: context.shellWidth.beside);
    final here = _rowOf(_here);
    return Spine(
      top: Row(
        children: [
          Expanded(
            child: Semantics(
              header: true,
              child: Text(t.settings.title, style: TextStyles.space, maxLines: 1, overflow: TextOverflow.ellipsis),
            ),
          ),
          if (context.shellWidth.placesAside)
            const Padding(
              padding: EdgeInsets.only(left: 4, right: 14),
              child: PlusButton(width: Sizes.newWidthTop, height: Sizes.newHeightTop),
            ),
        ],
      ),
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(Sizes.sheetMargin, 8, Sizes.sheetMargin, 10),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: context.fold.color.sheet,
            borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetRadius)),
          ),
          child: Select(
            (state) => state.devices?.length,
            builder: (context, devices, _) => Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (devices != null)
                  _Setting(
                    pic: Pic.phone,
                    name: t.settings.devices,
                    says: t.settings.canOpen(devices),
                    open: here == FixedRoute.devices,
                    isLast: false,
                    focus: _rows[FixedRoute.devices]!,
                    onPress: () => open(FixedRoute.devices),
                  ),
                ListenableBuilder(
                  listenable: context.themes,
                  builder: (context, _) => _Setting(
                    pic: Pic.theme,
                    name: t.settings.look,
                    says: context.themes.choice.word,
                    open: here == FixedRoute.look,
                    isFirst: devices == null,
                    hasLine: devices != null && here == null,
                    focus: _rows[FixedRoute.look]!,
                    onPress: () => open(FixedRoute.look),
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

class _Setting extends StatelessWidget {
  const _Setting({
    required this.pic,
    required this.name,
    required this.says,
    required this.open,
    required this.focus,
    required this.onPress,
    this.isFirst = true,
    this.isLast = true,
    this.hasLine = false,
  });
  final Pic pic;
  final String name;
  final String says;

  /// What it opens stands beside it.
  final bool open;
  final bool isFirst;
  final bool isLast;

  /// A line over it, from the row before.
  final bool hasLine;
  final FocusNode focus;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    const corner = Radius.circular(Sizes.sheetRadius);
    final row = Press(
      onPress: onPress,
      focusNode: focus,
      selected: open,
      color: open ? context.fold.row(BotPaint.channel).selected : null,
      hoverColor: open ? null : color.hover,
      radius: BorderRadius.vertical(top: isFirst ? corner : Radius.zero, bottom: isLast ? corner : Radius.zero),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.row),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(13, 3, 12, 3),
          child: Row(
            children: [
              Plate(pic, color: open ? color.sheet : color.plate),
              const SizedBox(width: Sizes.rowTextStart - 13 - Plate.size),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(name, style: TextStyles.strong),
                    Text(says, style: TextStyles.hint.copyWith(color: color.hintStrong)),
                  ],
                ),
              ),
              const SizedBox(width: 10),
              PicIcon(Pic.chevronRight, size: 18, stroke: 2.2, color: color.faint),
            ],
          ),
        ),
      ),
    );
    if (!hasLine) return row;
    // Under the row, so that its ground hides it when the pointer is there.
    return Stack(
      children: [
        Positioned(
          top: 0,
          left: Sizes.rowTextStart,
          right: 12,
          height: Sizes.border,
          child: ColoredBox(color: color.divider),
        ),
        row,
      ],
    );
  }
}
