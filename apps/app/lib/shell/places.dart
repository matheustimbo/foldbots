import 'dart:async';
import 'dart:ui' show SemanticsRole;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../store/groups.dart';
import '../store/select.dart';
import '../text/names.dart';
import '../theme/theme.dart';
import '../ui/avatar.dart';
import '../ui/icon.dart';
import '../ui/menu.dart';
import '../ui/press.dart';
import '../ui/round_button.dart';
import '../ui/rows.dart';
import '../ui/said.dart';
import '../ui/svg_path.dart';
import '../ui/toast.dart';
import '../words/words.dart';
import 'layout.dart';

/// How long the notice that a place does not exist stays.
const _notYet = Duration(seconds: 5);

/// Says that something does not exist in this version.
void sayMissing(BuildContext context, String place) => Toaster.of(context).say(t.places.notYet(place), stays: _notYet);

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

  /// Those this version has. The others say that they do not exist yet.
  bool get exists => this == bots || this == settings;
}

/// Opens the drawer of the places. It stands at the left of the list, at every width.
class PlacesButton extends StatelessWidget {
  const PlacesButton({required this.focusNode, required this.open, super.key});
  final FocusNode focusNode;

  /// Goes to a conversation, from a favorite.
  final void Function(ChannelId channelId) open;

  @override
  Widget build(BuildContext context) => RoundButton(
    Pic.drawer,
    label: t.places.label,
    focusNode: focusNode,
    onPress: () => MenuLayer.of(context).openDrawer(
      opener: focusNode,
      label: t.places.label,
      rows: (_) => Places(open: open),
    ),
  );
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
    final here = router.value.isSettings ? PlaceName.settings : PlaceName.bots;
    void press(PlaceName place) {
      menu.close();
      switch (place) {
        case PlaceName.bots:
          router.toBots(beside: beside);
        case PlaceName.settings:
          router.toSettings(beside: beside);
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
                      _DrawerRow(
                        lit: place == here,
                        onLit: _light,
                        dim: !place.exists,
                        selected: place == here,
                        waits: place == PlaceName.bots,
                        name: place.word,
                        onPress: () => press(place),
                        face: PicIcon(place.pic, size: 20, stroke: 1.75, color: place.exists ? color.text : color.hint),
                        gap: 13,
                        child: Text(
                          place.word,
                          style: TextStyles.place.copyWith(color: place.exists ? color.text : color.hint),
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

/// How many there are, in a round of its own.
class Count extends StatelessWidget {
  const Count(this.count, {super.key});
  final int count;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.fold.color.countBackground,
      borderRadius: const BorderRadius.all(Radius.circular(10)),
    ),
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      child: Text('$count', style: TextStyles.count.copyWith(color: context.fold.color.countText)),
    ),
  );
}

/// What a menu of things to make can make here. With no bot there is one thing to make, and the plus goes there.
typedef _Makes = ({bool bots, bool channels, bool first});

_Makes _makes(ClientState state) =>
    (bots: canMakeBots(state), channels: canMakeChannels(state), first: hasNoBotYet(state));

/// The plus over the list, and the menu of what it makes.
class PlusButton extends StatefulWidget {
  const PlusButton({super.key});

  @override
  State<PlusButton> createState() => _PlusButtonState();
}

class _PlusButtonState extends State<PlusButton> {
  final _node = FocusNode(debugLabel: 'the plus button');

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  void _press(_Makes makes) {
    if (!makes.bots && !makes.channels) return sayMissing(context, t.places.newRequest);
    if (makes.first) return _go(context, FixedRoute.newBot);
    MenuLayer.of(context).open(
      opener: _node,
      label: t.create.label,
      rows: (_) => SheetRows.bare(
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
      ),
    );
  }

  @override
  Widget build(BuildContext context) => Select(
    _makes,
    builder: (context, makes, _) => RoundButton(
      Pic.plus,
      onPress: () => _press(makes),
      label: !makes.bots && !makes.channels
          ? t.places.newRequest
          : makes.first
          ? t.create.bot.name
          : t.create.open,
      dim: !makes.bots && !makes.channels,
      focusNode: _node,
    ),
  );
}

/// At the foot of the list, near the thumb: what to make, and the look of the app.
class ActionsButton extends StatefulWidget {
  const ActionsButton({super.key});

  @override
  State<ActionsButton> createState() => _ActionsButtonState();
}

class _ActionsButtonState extends State<ActionsButton> {
  final _node = FocusNode(debugLabel: 'the actions');

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  void _press() {
    final makes = _makes(ClientScope.of(context).state);
    MenuLayer.of(context).open(
      opener: _node,
      label: t.places.actions,
      rows: (_) => SheetRows.bare(
        children: [
          ..._made(context, makes, says: false),
          MenuRow(icon: Pic.theme, name: t.settings.look, onPress: () => _go(context, FixedRoute.look)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) =>
      RoundButton(Pic.actions, label: t.places.actions, focusNode: _node, onPress: _press);
}

void _go(BuildContext context, AppRoute to) => RouterScope.of(context).go(to, beside: context.shellWidth.beside);

VoidCallback _later(BuildContext context, String name) => () {
  MenuLayer.of(context).close();
  sayMissing(context, name);
};

List<Widget> _made(BuildContext context, _Makes makes, {required bool says}) => [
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

/// The mark of the app: the paper cut-out of a bot, on a 32 grid.
class Mark extends StatelessWidget {
  const Mark({required this.size, super.key});
  final double size;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size.square(size), painter: const _MarkPainter());
}

class _MarkPainter extends CustomPainter {
  const _MarkPainter();

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 32);
    final paper = botColors[BotPaint.peach.index];
    void fill(String d, Color color) => canvas.drawPath(svgPath(d), Paint()..color = color);
    fill('M7 3H25Q29 3 29 7V20L20 29H7Q3 29 3 25V7Q3 3 7 3Z', paper);
    fill('M29 20H23Q20 20 20 23V29Z', Color.lerp(const Color(0xFFFFFFFF), paper, 0.45)!);
    fill(
      'M8.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0zM17.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0z',
      SignColors.ink,
    );
    canvas.drawPath(
      svgPath('M12.5 20Q15 22.4 17.5 20'),
      Paint()
        ..color = SignColors.ink
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2
        ..strokeCap = StrokeCap.round,
    );
  }

  @override
  bool shouldRepaint(_MarkPainter old) => false;
}

/// Where a press on a place goes, with the app at [route].
extension GoToPlace on AppRouter {
  void toBots({required bool beside}) {
    if (value == FixedRoute.settings) {
      up();
    } else if (value.isSettings) {
      go(FixedRoute.home, beside: beside);
    }
  }

  void toSettings({required bool beside}) {
    if (value != FixedRoute.settings) go(FixedRoute.settings, beside: beside);
  }
}
