import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../routes/route.dart';
import '../routes/router.dart';
import '../screens/table.dart';
import '../store/groups.dart';
import '../store/select.dart';
import '../theme/theme.dart';
import '../ui/icon.dart';
import '../ui/menu.dart';
import '../ui/round_button.dart';
import '../ui/svg_path.dart';
import '../ui/toast.dart';
import '../words/words.dart';
import 'layout.dart';

/// How long the notice that a place does not exist stays.
const _notYet = Duration(seconds: 5);

/// Says that something does not exist in this version.
void sayMissing(BuildContext context, String place) => Toaster.of(context).say(t.places.notYet(place), stays: _notYet);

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
      rows: (_) => placesMenu(open: open),
    ),
  );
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
typedef Makes = ({bool bots, bool channels, bool first});

Makes _makes(ClientState state) =>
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

  void _press(Makes makes) {
    if (!makes.bots && !makes.channels) return sayMissing(context, t.places.newRequest);
    if (makes.first) {
      return RouterScope.of(context).go(FixedRoute.newBot, beside: context.shellWidth.beside);
    }
    MenuLayer.of(context).open(opener: _node, label: t.create.label, rows: (_) => plusMenu(makes));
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
    MenuLayer.of(context).open(opener: _node, label: t.places.actions, rows: (_) => actionsMenu(makes));
  }

  @override
  Widget build(BuildContext context) =>
      RoundButton(Pic.actions, label: t.places.actions, focusNode: _node, onPress: _press);
}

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
    if (value == FixedRoute.settings || value is TasksRoute || value is RoutinesRoute) {
      up();
    } else if (value.isSettings || value.isTasks || value.isRoutines) {
      go(FixedRoute.home, beside: beside);
    }
  }

  void toSettings({required bool beside}) {
    if (value != FixedRoute.settings) go(FixedRoute.settings, beside: beside);
  }

  void toTasks({required bool beside}) {
    if (!value.isTasks) go(const TasksRoute(), beside: beside);
  }

  void toRoutines({required bool beside}) {
    if (!value.isRoutines) go(const RoutinesRoute(), beside: beside);
  }
}
