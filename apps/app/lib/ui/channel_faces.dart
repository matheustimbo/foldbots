import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../store/select.dart';
import '../theme/theme.dart';
import 'avatar.dart';

/// Up to this many faces fit. Past them, one less and how many more.
const _fit = 4;

/// Four in the box, with a little between them; and two, one over the other.
const _gap = 2.0;
const _small = (Sizes.rowFace - _gap) / 2;
const _pair = 24.0;

/// A channel by the faces of its bots, in the box of one face. `ChannelFaces.tsx`.
class ChannelFaces extends StatelessWidget {
  const ChannelFaces(this.botIds, {required this.around, super.key});
  final List<BotId> botIds;

  /// The colour of the ground: it shows between two faces that overlap.
  final Color around;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: SizedBox.square(
      dimension: Sizes.rowFace,
      child: Select(
        (state) => [for (final botId in botIds) ?botById(state, botId)],
        same: listEquals<Bot>,
        builder: (context, bots, _) => _faces(context, bots),
      ),
    ),
  );

  Widget _faces(BuildContext context, List<Bot> bots) {
    final color = context.fold.color;
    final shown = bots.length > _fit ? bots.sublist(0, _fit - 1) : bots;
    switch (shown) {
      case []:
        return Center(
          child: Text('#', style: TextStyles.title.copyWith(color: color.text)),
        );
      case [final only]:
        return Center(child: _face(only, 36));
      case [final under, final over]:
        return Stack(
          children: [
            Positioned(left: 0, top: 0, child: _face(under, _pair)),
            Positioned(
              left: Sizes.rowFace - _pair,
              top: Sizes.rowFace - _pair,
              child: _face(over, _pair, outline: around),
            ),
          ],
        );
      case [final first, final second, final third] when bots.length == 3:
        return Column(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            _face(first, _small),
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [_face(second, _small), _face(third, _small)],
            ),
          ],
        );
      default:
        return Wrap(
          spacing: _gap,
          runSpacing: _gap,
          children: [
            for (final bot in shown) _face(bot, _small),
            if (bots.length > shown.length)
              Container(
                width: _small,
                height: _small,
                alignment: Alignment.center,
                decoration: BoxDecoration(color: color.hover, shape: BoxShape.circle),
                child: Text(
                  '+${bots.length - shown.length}',
                  // Drawn with the faces, it keeps their scale.
                  textScaler: TextScaler.noScaling,
                  style: TextStyles.clock.copyWith(color: color.text, fontWeight: FontWeight.w600),
                ),
              ),
          ],
        );
    }
  }

  static Widget _face(Bot bot, double size, {Color? outline}) =>
      Avatar.still(bot, size: size, outline: outline, state: FoldieState.idle, key: ValueKey(bot.botId));
}
