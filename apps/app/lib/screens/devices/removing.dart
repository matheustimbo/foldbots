import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart' hide placeOf;

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/aloud.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/press.dart';
import '../../ui/still.dart';
import '../../words/words.dart';

/// The removal of a device, which cannot be taken back, so its button asks first ([Asking]). The page asks about one
/// device at a time, wherever its button is.
final class Removing extends ChangeNotifier {
  Asking? _asking;
  ClientId? _armed;
  bool _isOver = false;

  /// The device whose removal waits for the second press.
  ClientId? get armed => _armed;

  void _asks(ClientId clientId, Asking asking) {
    final before = _asking;
    if (before == asking) return;
    _asking = asking;
    _armed = clientId;
    before?.stop();
    notifyListeners();
  }

  void _ended(Asking asking) {
    if (_isOver || _asking != asking) return;
    _asking = null;
    _armed = null;
    notifyListeners();
  }

  /// The owner goes on without it.
  void stop() => _asking?.stop();

  @override
  void dispose() {
    _isOver = true;
    super.dispose();
  }
}

/// The button that removes a device, and the one that takes the question back.
class RemoveButton extends StatefulWidget {
  const RemoveButton({
    required this.clientId,
    required this.about,
    required this.removing,
    required this.onRemove,
    required this.says,
    required this.asks,
    this.of = '',
    this.name,
    this.height = 46,
    this.color,
    super.key,
  });

  final ClientId clientId;

  /// All of what the removal is about, as the page says it.
  final String about;
  final Removing removing;

  /// The owner said yes, and the client is about to be told.
  final VoidCallback onRemove;
  final String says;
  final String asks;

  /// After both, when the button says of which device.
  final String of;

  /// Read aloud after both, where only the place of the button says of which.
  final String? name;
  final double height;

  /// Its ground, until it asks.
  final Color? color;

  @override
  State<RemoveButton> createState() => _RemoveButtonState();
}

class _RemoveButtonState extends State<RemoveButton> {
  final _asking = Asking.standing();

  @override
  void initState() {
    super.initState();
    _asking.addListener(_tell);
  }

  void _tell() => _asking.isAsking ? widget.removing._asks(widget.clientId, _asking) : widget.removing._ended(_asking);

  @override
  void dispose() {
    final (removing, asking) = (widget.removing, _asking);
    // The page is not built again while a part of it goes.
    WidgetsBinding.instance.addPostFrameCallback((_) => removing._ended(asking));
    _asking.dispose();
    super.dispose();
  }

  void _asked() {
    ClientScope.of(context).client.forgetRemoval(widget.clientId);
    // What takes the question back comes under it, and may be past the foot of the list. This comes before the button's
    // own look at where it is, so that is the place the owner sees it in.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) reveal(context);
    });
  }

  void _confirmed() {
    widget.onRemove();
    ClientScope.of(context).client.removeDevice(widget.clientId);
  }

  @override
  Widget build(BuildContext context) {
    final wasAsking = _asking.isAsking;
    _asking.about(widget.about);
    if (wasAsking && !_asking.isAsking) {
      WidgetsBinding.instance.addPostFrameCallback((_) => widget.removing._ended(_asking));
    }
    final color = context.fold.color;
    final talk = context.talk;
    String aloud(String says) => widget.name == null ? '$says${widget.of}' : '$says ${isolate(widget.name!)}';
    return Select(
      (state) => switch (state.removals[widget.clientId]) {
        null || Failed() => false,
        _ => true,
      },
      builder: (context, isGoing, _) {
        if (isGoing) {
          return Semantics(
            container: true,
            button: true,
            enabled: false,
            label: aloud(t.devices.removing),
            excludeSemantics: true,
            child: _Face(
              height: widget.height,
              color: widget.color ?? color.removeButton,
              child: Wrap(
                alignment: WrapAlignment.center,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 10,
                children: [
                  const Dots(),
                  Text(
                    '${t.devices.removing}${widget.of}',
                    style: TextStyles.strong.copyWith(color: talk.answerText),
                    textAlign: TextAlign.center,
                  ),
                ],
              ),
            ),
          );
        }
        return ListenableBuilder(
          listenable: _asking,
          builder: (context, _) {
            final asks = _asking.isAsking;
            final says = asks ? widget.asks : widget.says;
            return Stack(
              children: [
                Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: 4,
                  children: [
                    AskPress(
                      asking: _asking,
                      onAsk: _asked,
                      onConfirm: _confirmed,
                      label: aloud(says),
                      radius: _Face.radius,
                      child: _Face(
                        height: widget.height,
                        color: asks ? null : widget.color ?? color.removeButton,
                        ring: asks ? color.stoppedTalk : null,
                        child: Text(
                          '$says${widget.of}',
                          style: TextStyles.strong.copyWith(color: asks ? color.stoppedTalk : talk.answerText),
                          textAlign: TextAlign.center,
                        ),
                      ),
                    ),
                    if (asks)
                      Press(
                        onPress: _asking.cancel,
                        radius: _Face.radius,
                        child: _Face(
                          height: widget.height,
                          child: Text(
                            t.devices.cancel,
                            style: TextStyles.strong.copyWith(color: talk.answerText),
                            textAlign: TextAlign.center,
                          ),
                        ),
                      ),
                  ],
                ),
                Aloud(asks ? t.devices.again : (_asking.wasWithdrawn ? t.confirm.withdrawn : null)),
              ],
            );
          },
        );
      },
    );
  }
}

class _Face extends StatelessWidget {
  const _Face({required this.height, required this.child, this.color, this.ring});
  static const radius = BorderRadius.all(Radius.circular(12));
  final double height;
  final Color? color;
  final Color? ring;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: color,
      borderRadius: radius,
      border: ring == null ? null : Border.all(color: ring!, width: 2),
    ),
    child: ConstrainedBox(
      constraints: BoxConstraints(minHeight: height),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 4),
        child: Center(widthFactor: 1, heightFactor: 1, child: child),
      ),
    ),
  );
}

/// What is left between what came on screen and the foot and the top of the list.
const _room = 12.0;
const _roomOver = 8.0;

/// Scrolls the list until the whole of what is in [context] is in view, or its start when it is taller. At once, so that
/// nothing moves under a finger.
void reveal(BuildContext context) {
  final list = Scrollable.maybeOf(context);
  final (around, view) = (placeOf(context), placeOf(list?.context));
  if (list == null || around == null || view == null) return;
  final by = around.bottom > view.bottom
      ? min(around.bottom - view.bottom + _room, around.top - view.top - _roomOver)
      : around.top < view.top
      ? around.top - view.top - _roomOver
      : 0.0;
  if (by == 0) return;
  final at = list.position;
  at.jumpTo((at.pixels + by).clamp(at.minScrollExtent, at.maxScrollExtent));
}
