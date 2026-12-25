import 'dart:async';

import 'package:flutter/widgets.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/moved.dart';
import '../../ui/page_frame.dart';
import '../../ui/part_name.dart';
import '../../ui/pill.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../words/words.dart';
import 'preview.dart';
import 'theme_name.dart';
import 'wave.dart';

const _darks = [ThemeChoice.dark, ThemeChoice.blue];
const _themes = [ThemeChoice.dark, ThemeChoice.blue, ThemeChoice.light];

/// "Aparência": the theme of the app on this device: `Look.tsx`. It follows the device, with the dark the owner prefers
/// at night, or stays in the one the owner fixes. Each press is seen at once: there is nothing to save.
class LookScreen extends StatelessWidget {
  const LookScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final themes = context.themes;
    final router = RouterScope.of(context);
    final back = switch (router.above) {
      FixedRoute.home => t.conversation.back,
      FixedRoute.settings => t.devices.back,
      _ => t.newBot.back,
    };
    final hint = TextStyles.hint.copyWith(color: context.talk.support);
    return ThemeWave(
      child: PageFrame(
        title: t.settings.look,
        back: back,
        onBack: context.shellWidth.beside ? null : router.up,
        child: ListenableBuilder(
          listenable: themes,
          builder: (context, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _Follow(themes),
              const SizedBox(height: 19),
              // The group of the cards says it.
              ExcludeSemantics(child: PartName(t.theme.label)),
              const SizedBox(height: 18),
              Radios<ThemeChoice>(
                label: t.theme.label,
                value: themes.choice,
                onPick: themes.choose,
                child: LayoutBuilder(
                  builder: (context, room) => Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: context.shellWidth.beside
                        ? 18
                        : room.maxWidth < 340
                        ? 8
                        : 10,
                    children: [for (final theme in _themes) Expanded(child: _ThemeCard(theme))],
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 18, 4, 0),
                child: Text(t.theme.onlyHere, style: hint),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The theme goes with the device, and which dark it has then.
class _Follow extends StatelessWidget {
  const _Follow(this.themes);
  final ThemeStore themes;

  @override
  Widget build(BuildContext context) {
    final follows = themes.choice == ThemeChoice.device;
    final hint = TextStyles.hint.copyWith(color: context.talk.support);
    return WashBox(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SwitchPress(
            on: follows,
            // Off, it stays in the theme that is on the screen.
            onToggle: (on) => themes.choose(
              on ? ThemeChoice.device : ThemeChoice.values.firstWhere((each) => each.fixed == themes.now),
            ),
            child: RowWords(name: t.theme.follow, says: Text(t.theme.followSays)),
          ),
          if (follows)
            Padding(
              padding: const EdgeInsets.fromLTRB(SheetRow.side, 0, SheetRow.side, 13),
              child: Radios<ThemeChoice>(
                label: t.theme.night,
                value: themes.darkChoice,
                onPick: themes.chooseDark,
                child: Wrap(
                  spacing: 12,
                  runSpacing: 7,
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    ExcludeSemantics(child: Text(t.theme.night, style: hint)),
                    Wrap(
                      spacing: 7,
                      runSpacing: 7,
                      children: [
                        for (final dark in _darks)
                          RadioPress(
                            value: dark,
                            radius: PillFace.radius,
                            builder: (context, {required chosen}) => PillFace(dark.word, taken: chosen, sides: 12),
                          ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// The app in little, in that theme, with its name.
class _ThemeCard extends StatelessWidget {
  const _ThemeCard(this.theme);
  final ThemeChoice theme;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final fixed = theme.fixed!;
    const name = TextStyles.choice;
    return RadioPress(
      value: theme,
      radius: ThemePreview.radius,
      builder: (context, {required chosen}) => Column(
        children: [
          Stack(
            children: [
              ThemePreview(
                fixed,
                bot: (still) => _Bounce(chosen: chosen, child: still),
              ),
              if (chosen) Positioned(top: 7, right: 7, child: PicIcon(Pic.check, size: 16, color: fixed.color.text)),
              // Around it, over nothing else of the page.
              if (chosen)
                Positioned.fill(
                  child: IgnorePointer(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        borderRadius: const BorderRadius.all(Radius.circular(22)),
                        border: Border.all(color: color.brand, width: 2, strokeAlign: 3),
                      ),
                    ),
                  ),
                ),
            ],
          ),
          const SizedBox(height: 10),
          // Not cut, however large its letters are.
          SizedBox(
            height: MediaQuery.textScalerOf(context).scale(name.fontSize!) * name.height!,
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Text(theme.word, style: name.copyWith(color: color.text), maxLines: 1),
            ),
          ),
        ],
      ),
    );
  }
}

/// The bot of a theme hops once as the owner takes it.
class _Bounce extends StatefulWidget {
  const _Bounce({required this.chosen, required this.child});
  final bool chosen;
  final Widget child;

  @override
  State<_Bounce> createState() => _BounceState();
}

class _BounceState extends State<_Bounce> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late final _hop = AnimationController(vsync: this, duration: Motion.bounce, value: 1);
  static final _size = TweenSequence<double>([
    TweenSequenceItem(tween: Tween(begin: 0.88, end: 1.08), weight: 1),
    TweenSequenceItem(tween: Tween(begin: 1.08, end: 1), weight: 1),
  ]);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didUpdateWidget(_Bounce old) {
    super.didUpdateWidget(old);
    if (widget.chosen && !old.chosen && !Motion.isReduced(context)) unawaited(_hop.forward(from: 0));
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(() => _hop.value = 1);

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _hop.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Moved(
    listens: _hop,
    away: (_) => (by: Offset.zero, scale: _size.transform(_hop.value), turn: 0, veil: 0),
    child: widget.child,
  );
}
