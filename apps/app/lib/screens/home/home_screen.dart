import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../shell/spine.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/said.dart';
import '../../words/words.dart';
import '../table.dart';
import 'home_list.dart';

/// The list, with the name of the space over it and the search at its foot: `Home.tsx`.
class HomeScreen extends StatefulWidget {
  const HomeScreen({required this.placesNode, required this.open, this.list, super.key});

  /// Of the button that opens the places.
  final FocusNode placesNode;

  /// Goes to a conversation, from the places.
  final void Function(ChannelId channelId) open;

  /// For the shell to reach the list.
  final GlobalKey<HomeListState>? list;

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  final _title = FocusNode(debugLabel: 'the name of the space', skipTraversal: true);
  final _searchFocus = FocusNode(debugLabel: 'the search');

  /// What the owner looks for, which a move of the cursor does not change.
  final _query = ValueNotifier('');

  @override
  void dispose() {
    _title.dispose();
    _searchFocus.dispose();
    _query.dispose();
    super.dispose();
  }

  /// Escape empties the search and leaves it.
  KeyEventResult _searchKey(FocusNode _, KeyEvent event) {
    if (event.logicalKey != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
    if (event is KeyDownEvent) {
      _query.value = '';
      _title.requestFocus();
    }
    return KeyEventResult.handled;
  }

  void _toTitle() => WidgetsBinding.instance
    ..addPostFrameCallback((_) {
      if (mounted) _title.requestFocus();
    })
    ..ensureVisualUpdate();

  @override
  Widget build(BuildContext context) => Spine(
    // Beside the bar of the places, nothing opens them. The name stays in the middle.
    start: context.hasRail
        ? const SizedBox(width: Sizes.touch)
        : PlacesButton(focusNode: widget.placesNode, open: widget.open),
    title: Select(
      (state) => state.space?.name ?? '',
      builder: (context, name, _) => Focus(
        focusNode: _title,
        child: Semantics(header: true, child: Said(name, lines: 1)),
      ),
    ),
    end: const PlusButton(),
    strip: noticesStrip(onLast: _title.requestFocus),
    foot: Row(
      spacing: 9,
      children: [
        const ActionsButton(),
        Expanded(
          child: Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onKeyEvent: _searchKey,
            child: searchField(label: t.home.search, hint: t.home.openSearch, query: _query, focusNode: _searchFocus),
          ),
        ),
      ],
    ),
    child: ValueListenableBuilder(
      valueListenable: _query,
      builder: (context, query, _) => HomeList(key: widget.list, query: query, onLost: _toTitle),
    ),
  );
}
