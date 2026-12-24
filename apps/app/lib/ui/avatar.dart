import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../theme/theme.dart';
import 'reactions.dart';

/// A bot's colour, on its face, its name and its requests. One this build does not know is `sand`.
BotPaint paintOf(Look look) => switch (look.color) {
  final BotColorKnown known => BotPaint.values.byName(known.name),
  _ => BotPaint.sand,
};

final _looks = Expando<FoldieLook>();
final _small = Expando<FoldieLook>();

/// A look as the Foldies draw it. A part this build does not know shows as the plainest one it has, the same for every
/// bot, and never one picked for the bot. The same object for the same [look].
FoldieLook lookOf(Look look) => _looks[look] ??= FoldieLook.upgrade(
  shape: switch (look.shape) {
    ShapeKnown(:final wire) => wire,
    _ => 'sprout',
  },
  paint: paintOf(look).name,
  eyes: switch (look.eyes) {
    EyesKnown(:final wire) => wire,
    _ => 'seed',
  },
  mouth: switch (look.mouth) {
    MouthKnown(:final wire) => wire,
    _ => 'none',
  },
  cheek: switch (look.cheek) {
    CheekKnown(:final wire) => wire,
    _ => 'plain',
  },
  temperament: switch (look.temperament) {
    TemperamentKnown(:final wire) => wire,
    _ => 'calm',
  },
);

/// The same bot among others, small and without its mouth.
FoldieLook smallLookOf(Look look) => _small[look] ??= lookOf(look).copyWith(mouth: FoldieMouth.none);

/// The face of each activity. One this build cannot name is still an activity: the bot works, it is never idle.
FoldieState faceOf(BotActivity activity) => switch (activity) {
  BotActivityKnown.idle => FoldieState.idle,
  BotActivityKnown.thinking => FoldieState.thinking,
  BotActivityKnown.working => FoldieState.working,
  BotActivityKnown.writing => FoldieState.writing,
  BotActivityKnown.awaitingApproval => FoldieState.awaitingApproval,
  BotActivityKnown.asking => FoldieState.asking,
  BotActivityKnown.done => FoldieState.done,
  BotActivityKnown.paused => FoldieState.paused,
  BotActivityKnown.error => FoldieState.error,
  BotActivityKnown.rateLimited => FoldieState.rateLimited,
  BotActivityUnknown() => FoldieState.working,
};

/// A bot's face. It always sits beside the bot's visible name, so a screen reader skips it.
class Avatar extends StatefulWidget {
  const Avatar(this.bot, {required this.size, super.key}) : still = false, outline = null, state = null;

  /// Drawn with no mouth, no motion and no reactions: a face among many, as in a channel. [outline] is the colour of
  /// the ground, which shows between it and the face that it lies over. [state]: that of what the bot does when null.
  const Avatar.still(this.bot, {required this.size, this.outline, this.state, super.key}) : still = true;

  final Bot bot;
  final double size;
  final bool still;
  final Color? outline;
  final FoldieState? state;

  @override
  State<Avatar> createState() => _AvatarState();
}

class _AvatarState extends State<Avatar> implements BotFaceListener {
  final _face = FoldieController();
  BotReactions? _reactions;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!widget.still) _reactions ??= BotReactions.of(context)..listen(widget.bot.botId, this);
  }

  @override
  void didUpdateWidget(Avatar old) {
    super.didUpdateWidget(old);
    if (old.bot.botId == widget.bot.botId && old.still == widget.still) return;
    _reactions?.leave(old.bot.botId, this);
    _reactions = widget.still ? null : (BotReactions.of(context)..listen(widget.bot.botId, this));
  }

  @override
  void dispose() {
    _reactions?.leave(widget.bot.botId, this);
    super.dispose();
  }

  @override
  void react(FoldieReaction reaction) => _face.react(reaction);
  @override
  void changed() => setState(() {});

  @override
  Widget build(BuildContext context) {
    final Avatar(:bot, :size, :outline) = widget;
    final state = widget.state ?? faceOf(bot.activity);
    if (!widget.still) {
      return Foldie(
        look: lookOf(bot.look),
        state: state,
        name: bot.name,
        size: size,
        controller: _face,
        modifiers: _reactions!.held(bot.botId),
        decorative: true,
        gestures: FoldieGestures.tap,
      );
    }
    if (outline == null) {
      return FoldieStill(look: smallLookOf(bot.look), state: state, name: bot.name, size: size, decorative: true);
    }
    return Foldie(
      look: smallLookOf(bot.look),
      state: state,
      name: bot.name,
      size: size,
      decorative: true,
      attention: FoldieAttention.none,
      gestures: FoldieGestures.none,
      reducedMotion: true,
      outline: outline,
    );
  }
}
