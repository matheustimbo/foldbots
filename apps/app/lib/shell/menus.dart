import 'dart:async';
import 'dart:ui' show SemanticsRole;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../screens/home/home_list.dart';
import '../screens/table.dart' show ListPlace;
import '../store/groups.dart';
import '../store/select.dart';
import '../text/names.dart';
import '../theme/theme.dart';
import '../ui/avatar.dart';
import '../ui/icon.dart';
import '../ui/menu.dart';
import '../ui/menu_row.dart';
import '../ui/press.dart';
import '../ui/rows.dart';
import '../ui/said.dart';
import '../words/words.dart';
import 'layout.dart';
import 'places.dart';

// What the drawer and the menus over the list have. It is a late part of the build: nobody needs it to see the list.

enum PlaceName {
  bots(Pic.bot),
  tasks(Pic.tasks),
  routines(Pic.clock),
  library(Pic.library),
  settings(Pic.sliders);

  const PlaceName(this.pic);
  final Pic pic;

  String get word => switch (this) {
    bots => t.places.bots,
    tasks => t.places.tasks,
    routines => t.places.routines,
    library => t.places.library,
    settings => t.places.settings,
  };

  /// Those that this version and the service have. The others say that they do not exist yet.
  bool existsIn(ClientState state) => switch (this) {
    bots || settings => true,
    tasks => hasTasks(state),
    routines => hasRoutines(state),
    library => false,
  };
}

/// The places of the app, and the bots that the owner pinned: what the drawer has.
class Places extends StatefulWidget {
  const Places({required this.open, super.key});
  final void Function(ChannelId channelId) open;

  @override
  State<Places> createState() => _PlacesState();
}

class _PlacesState extends State<Places> with SingleTickerProviderStateMixin {
  late final _way = AnimationController(vsync: this, value: 1);
  final _rows = GlobalKey();

  /// The row that the light goes to, and where it was.
  Rect? _to;
  Rect? _from;

  @override
  void dispose() {
    _way.dispose();
    super.dispose();
  }

  /// The light goes to the row in [context], which has the pointer or the focus now.
  void _light(BuildContext context) {
    final rows = _rows.currentContext?.findRenderObject();
    final row = context.findRenderObject();
    if (rows is! RenderBox || row is! RenderBox) return;
    final to = MatrixUtils.transformRect(row.getTransformTo(rows), Offset.zero & row.size);
    if (to == _to) return;
    _from = _to;
    _to = to;
    final time = Motion.of(this.context, Motion.rail);
    if (_from == null || time == Duration.zero) {
      _way.value = 0;
      _way.value = 1;
      return;
    }
    _way.duration = time;
    unawaited(_way.forward(from: 0));
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final router = RouterScope.of(context);
    final beside = context.shellWidth.beside;
    final menu = MenuLayer.of(context);
    final here = switch (ListPlace.of(router.value)) {
      ListPlace.bots => PlaceName.bots,
      ListPlace.settings => PlaceName.settings,
      ListPlace.tasks => PlaceName.tasks,
      ListPlace.routines => PlaceName.routines,
    };
    final shown = ClientScope.of(context);
    void press(PlaceName place) {
      menu.close();
      switch (place) {
        case PlaceName.bots:
          router.toBots(beside: beside);
        case PlaceName.settings:
          router.toSettings(beside: beside);
        case PlaceName.tasks when place.existsIn(shown.state):
          router.toTasks(beside: beside);
        case PlaceName.routines when place.existsIn(shown.state):
          router.toRoutines(beside: beside);
        case _:
          sayMissing(context, place.word);
      }
    }

    return SafeArea(
      right: false,
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 18),
        child: CustomPaint(
          painter: _RailPainter(_way, () => (_from, _to), color.wash),
          child: Column(
            key: _rows,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(10, 8, 10, 22),
                child: Semantics(
                  header: true,
                  child: Select(
                    (state) => state.space?.name ?? '',
                    builder: (context, name, _) => Said(name, style: TextStyles.role.copyWith(fontSize: 21), lines: 2),
                  ),
                ),
              ),
              Semantics(
                container: true,
                explicitChildNodes: true,
                role: SemanticsRole.navigation,
                label: t.places.label,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final place in PlaceName.values)
                      Select(
                        place.existsIn,
                        builder: (context, exists, _) => _DrawerRow(
                          lit: place == here,
                          onLit: _light,
                          dim: !exists,
                          selected: place == here,
                          waits: place == PlaceName.bots,
                          name: place.word,
                          onPress: () => press(place),
                          face: PicIcon(place.pic, size: 20, stroke: 1.75, color: exists ? color.text : color.hint),
                          gap: 13,
                          child: Text(
                            place.word,
                            style: TextStyles.place.copyWith(color: exists ? color.text : color.hint),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              Select<List<(Bot, ChannelId)>>(
                favoritesOf,
                same: listEquals,
                builder: (context, favorites, _) =>
                    favorites.isEmpty ? const SizedBox(height: 20) : _favorites(context, favorites, menu),
              ),
              _DrawerRow(
                onLit: _light,
                name: t.create.close,
                onPress: menu.close,
                face: PicIcon(Pic.close, size: 20, stroke: 1.75, color: color.hint),
                gap: 9,
                child: Text(t.create.close, style: TextStyles.place.copyWith(color: color.hint)),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _favorites(BuildContext context, List<(Bot, ChannelId)> favorites, MenuLayerState menu) {
    final color = context.fold.color;
    return Padding(
      padding: const EdgeInsets.only(top: 16, bottom: 20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            margin: const EdgeInsets.symmetric(horizontal: 10),
            padding: const EdgeInsets.only(top: 18, bottom: 6),
            decoration: BoxDecoration(
              border: Border(
                top: BorderSide(color: color.divider, width: Sizes.border),
              ),
            ),
            child: Semantics(
              header: true,
              child: Text(t.places.favorites, style: TextStyles.group.copyWith(color: color.hint)),
            ),
          ),
          for (final (bot, channelId) in favorites)
            _DrawerRow(
              key: ValueKey(channelId),
              onLit: _light,
              name: spokenName(bot),
              onPress: () {
                menu.leave();
                widget.open(channelId);
              },
              face: Avatar(bot, size: 28),
              gap: 9,
              child: Said.bot(
                bot,
                style: TextStyles.place.copyWith(color: color.text),
                beside: TextStyles.aside.copyWith(color: color.hint),
                lines: 1,
              ),
            ),
        ],
      ),
    );
  }
}

class _DrawerRow extends StatefulWidget {
  const _DrawerRow({
    required this.onLit,
    required this.name,
    required this.onPress,
    required this.face,
    required this.gap,
    required this.child,
    this.lit = false,
    this.dim = false,
    this.selected,
    this.waits = false,
    super.key,
  });

  /// The light is here as the drawer opens.
  final bool lit;
  final ValueChanged<BuildContext> onLit;
  final String name;
  final VoidCallback onPress;
  final Widget face;
  final double gap;
  final Widget child;
  final bool dim;
  final bool? selected;

  /// It says how many rows need the owner.
  final bool waits;

  @override
  State<_DrawerRow> createState() => _DrawerRowState();
}

class _DrawerRowState extends State<_DrawerRow> {
  late final _node = FocusNode(debugLabel: 'the place ${widget.name}')..addListener(_focused);

  @override
  void initState() {
    super.initState();
    if (!widget.lit) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.onLit(context);
    });
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  void _focused() {
    if (_node.hasFocus) widget.onLit(context);
  }

  @override
  Widget build(BuildContext context) =>
      widget.waits ? Select((state) => groupsOf(state).waiting.length, builder: (_, n, _) => _row(n)) : _row(0);

  Widget _row(int waiting) => Press(
    onPress: widget.onPress,
    focusNode: _node,
    label: waiting > 0 ? '${widget.name}, ${t.places.waiting(waiting)}' : widget.name,
    selected: widget.selected,
    dim: widget.dim,
    radius: const BorderRadius.all(Radius.circular(14)),
    onGround: (over) => over ? widget.onLit(context) : null,
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 49),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
        child: Row(
          children: [
            widget.face,
            SizedBox(width: widget.gap),
            Expanded(child: widget.child),
            if (waiting > 0) Count(waiting),
          ],
        ),
      ),
    ),
  );
}

/// The light under a row of the drawer, on its way from the one before it.
class _RailPainter extends CustomPainter {
  _RailPainter(this.way, this.rects, this.color) : super(repaint: way);
  final Animation<double> way;
  final (Rect?, Rect?) Function() rects;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final (from, to) = rects();
    if (to == null) return;
    var rect = to;
    if (from != null && way.value < 1) {
      final at = Motion.railCurve.transform(way.value);
      final off = from.top - to.top;
      final away = along(at, [(0, off), (0.5, off * 0.23), (1, 0)]);
      final tall = along(at, const [(0, 1), (0.5, 1.18), (1, 1)]);
      rect = Rect.fromCenter(center: to.center.translate(0, away), width: to.width, height: to.height * tall);
    }
    canvas.drawRRect(RRect.fromRectAndRadius(rect, const Radius.circular(14)), Paint()..color = color);
  }

  @override
  bool shouldRepaint(_RailPainter old) => old.way != way || old.color != color;
}

/// What the plus over the list makes.
class PlusMenu extends StatelessWidget {
  const PlusMenu(this.makes, {super.key});
  final Makes makes;

  @override
  Widget build(BuildContext context) => SheetRows.bare(
    children: [
      MenuRow(
        icon: Pic.letter,
        name: t.create.request.name,
        says: t.create.request.says,
        off: true,
        onPress: _later(context, t.create.request.name),
      ),
      ..._made(context, makes, says: true),
    ],
  );
}

/// What the button at the foot of the list has.
class ActionsMenu extends StatelessWidget {
  const ActionsMenu(this.makes, {super.key});
  final Makes makes;

  @override
  Widget build(BuildContext context) => SheetRows.bare(
    children: [
      ..._made(context, makes, says: false),
      MenuRow(icon: Pic.theme, name: t.settings.look, onPress: () => _go(context, FixedRoute.look)),
    ],
  );
}

void _go(BuildContext context, AppRoute to) => RouterScope.of(context).go(to, beside: context.shellWidth.beside);

VoidCallback _later(BuildContext context, String name) => () {
  MenuLayer.of(context).close();
  sayMissing(context, name);
};

List<Widget> _made(BuildContext context, Makes makes, {required bool says}) => [
  MenuRow(
    icon: Pic.bot,
    name: t.create.bot.name,
    says: says ? t.create.bot.says : null,
    off: !makes.bots,
    onPress: makes.bots ? () => _go(context, FixedRoute.newBot) : _later(context, t.create.bot.name),
  ),
  MenuRow(
    icon: Pic.talk,
    name: t.create.channel.name,
    says: says ? t.create.channel.says : null,
    off: !makes.channels,
    onPress: makes.channels ? () => _go(context, FixedRoute.newChannel) : _later(context, t.create.channel.name),
  ),
];

/// What the row of a conversation offers for its bot.
class RowMenu extends StatelessWidget {
  const RowMenu(this.list, this.was, this.channelId, {super.key});
  final HomeListState list;

  /// The bot as it was when the menu opened.
  final Bot was;
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Select(
    (state) {
      final bot = botById(state, was.botId);
      return (bot: bot ?? was, edits: bot != null && hasEditPage(state, bot), pauses: bot != null && mayPause(state));
    },
    builder: (context, has, _) {
      final menu = MenuLayer.of(context);
      final bot = has.bot;
      final isPaused = bot.paused == true;
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 6, 12, 10),
            child: Row(
              spacing: 10,
              children: [
                Avatar(bot, size: Sizes.rowBot),
                Expanded(child: Said.bot(bot, style: TextStyles.strong, lines: 1)),
              ],
            ),
          ),
          SheetRows.bare(
            children: [
              MenuRow(
                icon: Pic.talk,
                name: t.rowMenu.open,
                onPress: () {
                  menu.leave();
                  list.open(channelId);
                },
              ),
              if (has.edits)
                MenuRow(
                  icon: Pic.pencil,
                  name: t.rowMenu.edit,
                  onPress: () {
                    menu.leave();
                    list.edit(bot.botId, channelId);
                  },
                ),
              if (has.pauses)
                MenuRow(
                  icon: isPaused ? Pic.play : Pic.pause,
                  name: isPaused ? t.editBot.resume.name : t.editBot.pause.name,
                  says: !isPaused && isAtWork(bot) ? t.editBot.pause.atWork : null,
                  onPress: () {
                    menu.close();
                    ClientScope.of(context).client.setPaused(bot.botId, paused: !isPaused);
                  },
                ),
            ],
          ),
        ],
      );
    },
  );
}
