import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/allowed.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../store/groups.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/carry.dart';
import '../../ui/icon.dart';
import '../../ui/moved.dart';
import '../../ui/notice.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../edit_bot/bot_pages.dart';
import '../table.dart';
import 'away.dart';
import 'favorites.dart';
import 'row_words.dart';
import 'rows_motion.dart';
import 'talk_row.dart';

/// The conversations, grouped by what each needs of the owner. A closed group still shows the one that is open beside
/// the list.
class HomeList extends StatefulWidget {
  const HomeList({required this.query, required this.onLost, super.key});

  /// What the owner looks for. Empty: they do not.
  final String query;

  /// What had the focus is gone, and nothing in the list can take it.
  final VoidCallback onLost;

  @override
  State<HomeList> createState() => HomeListState();
}

typedef _Shows = ({HomeRows rows, bool noneWaiting, bool older, bool noBots, bool? hadBots});

class HomeListState extends State<HomeList> with TickerProviderStateMixin {
  late final AppRouter _router = RouterScope.of(context);
  late final _client = ClientScope.of(context);
  final _scroll = ScrollController();
  final _focus = FocusNode(debugLabel: 'the list', canRequestFocus: false, skipTraversal: true);
  final _heads = {for (final group in RowGroup.values) group: GlobalKey()};
  final _bodies = {for (final group in RowGroup.values) group: GlobalKey()};
  final _openGroups = {...RowGroup.values};
  final _nodes = <HomeRowId, FocusNode>{};
  final _made = <(RowGroup, HomeRowId), TalkRow>{};
  final _openBeside = ValueNotifier<ChannelId?>(null);

  /// The conversation the owner went to from here, on a phone.
  ChannelId? _from;

  /// What moves in the list while a page opens over it, or a row goes to another place.
  late final RowsMotion moves = RowsMotion(this);

  /// Where the finger was on what was pressed last, for its page to open out of there: a row, or a favorite.
  ({ChannelId channelId, Rect from, FacePlace place})? _pressed;

  /// That, once: if it was to go to [channelId].
  ({Rect from, FacePlace place})? takePressed(ChannelId channelId) {
    final pressed = _pressed;
    _pressed = null;
    return pressed == null || pressed.channelId != channelId ? null : (from: pressed.from, place: pressed.place);
  }

  /// The conversation that is open beside the list.
  ValueListenable<ChannelId?> get openBeside => _openBeside;

  @override
  void initState() {
    super.initState();
    _router.addListener(_moved);
    _client.addListener(_findOpen);
    _openBeside.addListener(() => setState(() {}));
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _openBeside.value = _open();
  }

  @override
  void dispose() {
    _router.removeListener(_moved);
    _client.removeListener(_findOpen);
    _openBeside.dispose();
    moves.dispose();
    _scroll.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _findOpen() => _openBeside.value = _open();

  ChannelId? _open() => !context.shellWidth.beside
      ? null
      : switch (allowed(_client.state, _router.value)) {
          TalkRoute(:final channelId) || EditChannelRoute(:final channelId) => channelId,
          EditBotRoute(:final botId) => channelOfBot(_client.state, botId)?.channelId,
          _ => null,
        };

  void _moved() {
    _findOpen();
    if (_router.value != FixedRoute.home) return;
    final from = _from;
    _from = null;
    if (from != null && !context.shellWidth.beside) {
      // A conversation the owner answered may have gone to a closed group, with no row to come back to.
      WidgetsBinding.instance.addPostFrameCallback((_) => _focusRow(from));
      return;
    }
    // A page that went with its conversation took the focus with it.
    if (_router.last case TalkRoute(:final channelId) || EditChannelRoute(:final channelId)
        when talkIn(_client.state, channelId) == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final now = FocusManager.instance.primaryFocus;
        if (mounted && (now is FocusScopeNode || !(now?.context?.mounted ?? false))) widget.onLost();
      });
    }
  }

  /// [from]: what was pressed, of the kind [place].
  void open(ChannelId channelId, {BuildContext? from, FacePlace place = FacePlace.row}) {
    _from = channelId;
    _pressed = switch (from?.findRenderObject()) {
      final RenderBox box when box.hasSize => (
        channelId: channelId,
        from: box.localToGlobal(Offset.zero) & box.size,
        place: place,
      ),
      _ => null,
    };
    if (context.shellWidth.beside) moves.nod(channelId);
    _router.go(TalkRoute(channelId), beside: context.shellWidth.beside);
  }

  /// To the page that edits [botId], which goes back to what is open beside the list. [channelId] is of its row.
  void edit(BotId botId, ChannelId channelId) {
    _from = channelId;
    final back = !context.shellWidth.beside
        ? null
        : switch (allowed(_client.state, _router.value)) {
            TalkRoute(channelId: final open) => open,
            EditBotRoute(:final back) => back,
            _ => null,
          };
    openBotEdit(context, botId, back: back);
  }

  // The focus

  void rowIsThere(HomeRowId id, FocusNode node) => _nodes[id] = node;

  void rowIsGone(HomeRowId id, FocusNode node) {
    if (identical(_nodes[id], node)) _nodes.remove(id);
    if (!node.hasFocus) return;
    // Its conversation went to another group, where its row is a new one.
    node.unfocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final now = FocusManager.instance.primaryFocus;
      if (now == null || now is FocusScopeNode || identical(now, node)) _focusRow(id.channelId);
    });
  }

  /// The row of the conversation beside the list takes the focus. False: it has it, or there is none.
  bool focusOpenRow() {
    final open = _openBeside.value;
    final node = _nodes.entries.where((row) => row.key.channelId == open).firstOrNull?.value;
    if (node == null || node.hasPrimaryFocus) return false;
    node.requestFocus();
    return true;
  }

  void _focusRow(ChannelId channelId) {
    if (!mounted) return;
    for (final MapEntry(key: id, value: node) in _nodes.entries) {
      if (id.channelId == channelId) return node.requestFocus();
    }
    widget.onLost();
  }

  /// The arrows go from one button of the list to the next.
  KeyEventResult _walk(FocusNode _, KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        keys.isShiftPressed ||
        keys.isControlPressed ||
        keys.isAltPressed ||
        keys.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _step(1);
      case LogicalKeyboardKey.arrowUp:
        _step(-1);
      case LogicalKeyboardKey.home:
        _end(0, (buttons) => buttons.first);
      case LogicalKeyboardKey.end:
        _end(_scroll.position.maxScrollExtent, (buttons) => buttons.last);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  /// The buttons that are there, in the order of the list. A row that has the focus and is scrolled away has no place.
  List<FocusNode> _buttons() =>
      [
        for (final node in _focus.traversalDescendants)
          if (node.context != null && !node.rect.hasNaN && !node.rect.isEmpty) node,
      ]..sort((a, b) {
        final (one, other) = (a.rect, b.rect);
        // Favorites stand side by side.
        return (one.top - other.top).abs() < 1 ? one.left.compareTo(other.left) : one.top.compareTo(other.top);
      });

  void _step(int by) {
    final now = FocusManager.instance.primaryFocus;
    if (now?.context == null) return;
    final buttons = _buttons();
    final at = buttons.indexOf(now!);
    if (at < 0) {
      unawaited(Scrollable.ensureVisible(now.context!));
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _buttons().contains(now)) _step(by);
      });
      return;
    }
    final to = at + by;
    if (to < 0 || to >= buttons.length) return;
    _reveal((buttons[to]..requestFocus()).rect);
  }

  /// Scrolls as little as shows what is at [rect], between the title and the search that float over the list.
  void _reveal(Rect rect) {
    final box = _scroll.position.context.storageContext.findRenderObject()! as RenderBox;
    final view = MediaQuery.paddingOf(context).deflateRect(box.localToGlobal(Offset.zero) & box.size);
    final off = rect.top < view.top ? rect.top - view.top : max(0.0, rect.bottom - view.bottom);
    if (off != 0) _scroll.jumpTo((_scroll.offset + off).clamp(0, _scroll.position.maxScrollExtent));
  }

  void _end(double offset, FocusNode Function(List<FocusNode> buttons) pick) {
    _scroll.jumpTo(offset);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final buttons = mounted ? _buttons() : const <FocusNode>[];
      if (buttons.isNotEmpty) pick(buttons).requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  // The groups

  void _toggle(RowGroup group) {
    if (_openGroups.contains(group)) return setState(() => _openGroups.remove(group));
    setState(() => _openGroups.add(group));
    moves.unfold(groupsOf(_client.state).of(group));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final rows = _sliver(_bodies[group]!);
      if (rows == null) return;
      final end = rows.constraints.precedingScrollExtent + rows.geometry!.scrollExtent;
      final foot = MediaQuery.paddingOf(context).bottom;
      if (end > _scroll.offset + _scroll.position.viewportDimension - foot) _scrollTo(_startOf(group));
    });
  }

  RenderSliver? _sliver(GlobalKey key) => key.currentContext?.findRenderObject() as RenderSliver?;

  /// Where a group starts right under the title.
  double _startOf(RowGroup group) =>
      max(0, (_sliver(_heads[group]!)?.constraints.precedingScrollExtent ?? 0) - MediaQuery.paddingOf(context).top);

  void _scrollTo(double offset) {
    final to = min(offset, _scroll.position.maxScrollExtent);
    final duration = Motion.of(context, Motion.scroll);
    if (duration == Duration.zero) return _scroll.jumpTo(to);
    unawaited(_scroll.animateTo(to, duration: duration, curve: Motion.scrollCurve));
  }

  // What is on screen

  _Shows _shows(ClientState state) {
    final all = groupsOf(state);
    final wanted = wantedIn(widget.query);
    return (
      rows: wanted.isEmpty ? all : matching(state, all, wanted),
      noneWaiting: all.waiting.isEmpty,
      older: state.olderRemoved && offers(state, AbilityKnown.removeBots),
      noBots: hasNoBotYet(state),
      hadBots: state.hadBots,
    );
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => HomeListScope(
      list: this,
      narrow: isNarrow(context, box.maxWidth),
      child: Focus(
        focusNode: _focus,
        onKeyEvent: _walk,
        child: Select(_shows, builder: (context, shows, _) => _slivers(context, shows)),
      ),
    ),
  );

  /// The rows as the list had them last, to move those that are elsewhere now.
  HomeRows? _shown;

  Widget _slivers(BuildContext context, _Shows shows) {
    final (:rows, :noneWaiting, :older, :noBots, :hadBots) = shows;
    final wanted = wantedIn(widget.query);
    if (_shown != null && _shown != rows && wanted.isEmpty && context.shellWidth.beside) moves.settle(_nodes);
    _shown = rows;
    final none = rows.waiting.isEmpty && rows.working.isEmpty && rows.talks.isEmpty;
    final room = MediaQuery.paddingOf(context);
    final side = context.shellWidth.placesAside ? 12.0 : Sizes.sheetMargin;
    return CustomScrollView(
      controller: _scroll,
      slivers: [
        SliverPadding(
          padding: EdgeInsets.only(top: room.top),
          sliver: SliverToBoxAdapter(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_openBeside.value == null) const _SpaceFull(),
                AwayStrip(onDismissed: widget.onLost),
                if (wanted.isEmpty) Favorites(this),
                if (noBots && !context.shellWidth.beside)
                  noBotYet()
                else if (noBots)
                  _Says(hadBots == false ? t.newBot.first.noneYet : t.newBot.emptySpace.says)
                else if (noneWaiting && wanted.isEmpty)
                  _Says(t.home.noneWaiting),
              ],
            ),
          ),
        ),
        for (final group in RowGroup.values)
          SliverPadding(
            key: ValueKey(group),
            padding: EdgeInsets.symmetric(horizontal: side),
            sliver: SliverMainAxisGroup(
              slivers: _group(
                context,
                group,
                rows.of(group),
                older: older && group == RowGroup.talks && wanted.isEmpty && _openGroups.contains(group),
              ),
            ),
          ),
        if (none && wanted.isNotEmpty) SliverToBoxAdapter(child: _Says(t.home.noMatch(isolate(widget.query)))),
        SliverPadding(padding: EdgeInsets.only(bottom: room.bottom)),
      ],
    );
  }

  List<Widget> _group(BuildContext context, RowGroup group, List<HomeRowId> rows, {bool older = false}) {
    if (rows.isEmpty) return const [];
    final isOpen = _openGroups.contains(group) || wantedIn(widget.query).isNotEmpty;
    final shown = isOpen
        ? rows
        : [
            for (final row in rows)
              if (row.channelId == _openBeside.value) row,
          ];
    return [
      SliverToBoxAdapter(
        key: _heads[group],
        child: Moved(
          listens: moves,
          away: moves.ofHead,
          veil: context.fold.color.listBackground,
          child: _Head(group, count: rows.length, closed: isOpen ? null : rows, onToggle: () => _toggle(group)),
        ),
      ),
      if (shown.isNotEmpty)
        SliverPadding(
          key: _bodies[group],
          padding: const EdgeInsets.only(bottom: 11),
          sliver: SliverMainAxisGroup(
            slivers: [
              _Rows(count: shown.length, indexOf: shown.indexOf, row: (i) => _row(group, shown[i])),
              if (older) SliverToBoxAdapter(child: _Older(_client.client.readOlderRemoved)),
            ],
          ),
        ),
    ];
  }

  /// The same widget while the row is where it was, so that a list that changes builds again only what moved.
  TalkRow _row(RowGroup group, HomeRowId id) => _made[(group, id)] ??= TalkRow(group, id, key: ValueKey(id));
}

/// Gives the list to its rows.
class HomeListScope extends InheritedWidget {
  const HomeListScope({required this.list, required this.narrow, required super.child, super.key});
  final HomeListState list;

  /// There is little room for the text.
  final bool narrow;

  static HomeListScope of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<HomeListScope>()!;

  @override
  bool updateShouldNotify(HomeListScope old) => old.list != list || old.narrow != narrow;
}

/// The rows of a group. They are all as tall as one, so that the list knows where each is without building the others.
/// With little room for the text they are not.
class _Rows extends StatelessWidget {
  const _Rows({required this.count, required this.indexOf, required this.row});
  final int count;
  final int Function(HomeRowId id) indexOf;
  final TalkRow Function(int i) row;

  @override
  Widget build(BuildContext context) {
    final delegate = SliverChildBuilderDelegate(
      (context, i) => row(i),
      childCount: count,
      findChildIndexCallback: (key) => switch (indexOf((key as ValueKey<HomeRowId>).value)) {
        < 0 => null,
        final i => i,
      },
    );
    return HomeListScope.of(context).narrow
        ? SliverList(delegate: delegate)
        : SliverPrototypeExtentList(delegate: delegate, prototypeItem: RowFrame.measure);
  }
}

/// The name of a group, which opens and closes it.
class _Head extends StatelessWidget {
  const _Head(this.group, {required this.count, required this.closed, required this.onToggle});
  final RowGroup group;
  final int count;

  /// The rows of a group that is closed. It says what is in it.
  final List<HomeRowId>? closed;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final narrow = HomeListScope.of(context).narrow;
    final name = Text(switch (group) {
      RowGroup.waiting => t.home.waiting,
      RowGroup.working => t.home.working,
      RowGroup.talks => t.home.talks,
    });
    final inside = closed == null
        ? null
        : Select(
            (state) => insideOf(state, group, closed!),
            builder: (context, inside, _) => Text(
              inside,
              style: TextStyles.situation,
              textAlign: narrow ? TextAlign.start : TextAlign.end,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          );
    return MergeSemantics(
      child: Semantics(
        header: true,
        child: Press(
          onPress: onToggle,
          expanded: closed == null,
          radius: const BorderRadius.all(Radius.circular(12)),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: Sizes.groupHead),
            child: DefaultTextStyle.merge(
              style: TextStyles.group.copyWith(color: color.hint),
              child: Row(
                spacing: 7,
                children: [
                  if (narrow)
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Wrap(spacing: 7, children: [name, Count(count)]),
                          ?inside,
                        ],
                      ),
                    )
                  else ...[
                    name,
                    Count(count),
                    Expanded(child: inside ?? const SizedBox.shrink()),
                  ],
                  Padding(
                    padding: const EdgeInsets.only(right: 1),
                    child: PicIcon(closed == null ? Pic.chevronDown : Pic.chevronRight, size: 16, stroke: 1.75),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A line of the app's own, between the groups.
class _Says extends StatelessWidget {
  const _Says(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Sizes.groupHeadMargin, 6, Sizes.groupHeadMargin, 8),
    child: Text(text, style: TextStyles.hint.copyWith(color: context.fold.color.hint)),
  );
}

class _SpaceFull extends StatelessWidget {
  const _SpaceFull();

  @override
  Widget build(BuildContext context) => Select(
    (state) => state.spaceFull ?? false,
    builder: (context, isFull, _) => isFull
        ? NoticeSheet(child: Semantics(container: true, liveRegion: true, child: Text(t.app.spaceFull)))
        : const SizedBox.shrink(),
  );
}

/// Asks for the conversations of bots that were removed before those in the list.
class _Older extends StatelessWidget {
  const _Older(this.onPress);
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.touch),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16),
        child: Center(
          child: Text(
            t.conversation.older,
            textAlign: TextAlign.center,
            style: TextStyles.hint.copyWith(decoration: TextDecoration.underline),
          ),
        ),
      ),
    ),
  );
}
