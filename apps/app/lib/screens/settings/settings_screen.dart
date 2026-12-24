import 'package:flutter/widgets.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/rows.dart';
import '../../words/words.dart';
import '../look/theme_name.dart';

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
        padding: const EdgeInsets.only(top: 12, bottom: 16),
        child: Select(
          (state) => state.devices?.length,
          builder: (context, devices, _) => SheetRows(
            children: [
              if (devices != null)
                PlateRow(
                  key: const ValueKey(FixedRoute.devices),
                  icon: Pic.phone,
                  picColor: context.fold.color.text,
                  name: t.settings.devices,
                  says: Text(t.settings.canOpen(devices)),
                  selected: here == FixedRoute.devices,
                  focusNode: _rows[FixedRoute.devices],
                  onPress: () => open(FixedRoute.devices),
                ),
              PlateRow(
                key: const ValueKey(FixedRoute.look),
                icon: Pic.theme,
                picColor: context.fold.color.text,
                name: t.settings.look,
                says: ListenableBuilder(
                  listenable: context.themes,
                  builder: (context, _) => Text(context.themes.choice.word),
                ),
                selected: here == FixedRoute.look,
                focusNode: _rows[FixedRoute.look],
                onPress: () => open(FixedRoute.look),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
