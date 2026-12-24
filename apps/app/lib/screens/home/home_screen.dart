import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../shell/layout.dart';
import '../../shell/notices.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../words/words.dart';
import 'home_list.dart';
import 'search_field.dart';

/// The list, with the name of the space or the search over it: `Home.tsx`.
class HomeScreen extends StatefulWidget {
  const HomeScreen({this.list, super.key});

  /// For the shell to reach the list.
  final GlobalKey<HomeListState>? list;

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  final _title = FocusNode(debugLabel: 'the name of the space', skipTraversal: true);
  final _searchButton = FocusNode(debugLabel: 'the search');

  /// What the owner looks for. Null: the name of the space is there instead.
  String? _query;

  @override
  void dispose() {
    _title.dispose();
    _searchButton.dispose();
    super.dispose();
  }

  void _closeSearch() {
    setState(() => _query = null);
    _focusAfter(_searchButton);
  }

  /// The place that takes the focus may be built only now.
  void _focusAfter(FocusNode node) => WidgetsBinding.instance
    ..addPostFrameCallback((_) {
      if (mounted) node.requestFocus();
    })
    ..ensureVisualUpdate();

  KeyEventResult _searchKey(FocusNode _, KeyEvent event) {
    if (event.logicalKey != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
    if (event is KeyDownEvent) _closeSearch();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Spine(
    strip: NoticesStrip(onLast: _title.requestFocus),
    top: Row(
      children: [
        Expanded(child: _query == null ? _name() : _search()),
        if (context.shellWidth.placesAside)
          const Padding(
            padding: EdgeInsets.only(left: 4, right: 14),
            child: PlusButton(width: Sizes.newWidthTop, height: Sizes.newHeightTop),
          ),
      ],
    ),
    // While it searches, the name is not there to take the focus.
    child: HomeList(
      key: widget.list,
      query: _query,
      onLost: () => _focusAfter(_query == null ? _title : _searchButton),
    ),
  );

  Widget _name() => Row(
    children: [
      Expanded(
        child: Select(
          (state) => state.space?.name ?? '',
          builder: (context, name, _) => Focus(
            focusNode: _title,
            child: Semantics(header: true, child: Said(name, style: TextStyles.space, lines: 1)),
          ),
        ),
      ),
      _BarButton(
        Pic.search,
        label: t.home.openSearch,
        focusNode: _searchButton,
        onPress: () => setState(() => _query = ''),
      ),
    ],
  );

  Widget _search() => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _searchKey,
    child: Row(
      children: [
        const PicIcon(Pic.search, size: 20),
        const SizedBox(width: 10),
        Expanded(
          child: SearchField(label: t.home.search, onChanged: (query) => setState(() => _query = query)),
        ),
        const SizedBox(width: 10),
        _BarButton(Pic.close, label: t.home.closeSearch, onPress: _closeSearch),
      ],
    ),
  );
}

class _BarButton extends StatelessWidget {
  const _BarButton(this.pic, {required this.label, required this.onPress, this.focusNode});
  final Pic pic;
  final String label;
  final VoidCallback onPress;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    label: label,
    focusNode: focusNode,
    focusColor: context.fold.color.focusTop,
    radius: const BorderRadius.all(Radius.circular(12)),
    child: SizedBox.square(
      dimension: Sizes.touch,
      child: Center(child: PicIcon(pic, size: 22)),
    ),
  );
}
