import 'package:flutter/widgets.dart';

import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../words/words.dart';
import 'option.dart';
import 'preview.dart';
import 'theme_name.dart';

const _darks = [ThemeChoice.dark, ThemeChoice.blue];
const _themes = [ThemeChoice.light, ThemeChoice.dark, ThemeChoice.blue];

/// "Aparência": the theme of the app on this device: `Look.tsx`. It follows the device, with the dark the owner prefers
/// at night, or stays in the one the owner fixes. Each press is seen at once: there is nothing to save.
class LookScreen extends StatelessWidget {
  const LookScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final width = context.shellWidth;
    final themes = context.themes;
    return PageFrame(
      title: t.settings.look,
      back: t.devices.back,
      onBack: width.beside ? null : RouterScope.of(context).up,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ListenableBuilder(
            listenable: themes,
            builder: (context, _) => RadioGroup<ThemeChoice>(
              groupValue: themes.choice,
              onChanged: (choice) => themes.choose(choice!),
              child: Semantics(
                label: t.theme.label,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _Follow(themes),
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: width.placesAside ? 14 : 10,
                        children: [for (final theme in _themes) Expanded(child: _ThemeCard(theme))],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(22, 12, 22, 0),
            child: Text(t.theme.onlyHere, style: TextStyles.hint.copyWith(color: context.talk.support)),
          ),
        ],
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
    final color = context.fold.color;
    final talk = context.talk;
    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 0, 10, 10),
      child: DecoratedBox(
        decoration: BoxDecoration(color: color.sheet, borderRadius: const BorderRadius.all(Radius.circular(14))),
        child: Padding(
          padding: const EdgeInsets.all(4),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Option(
                ThemeChoice.device,
                radius: 12,
                builder: (context, isChosen) => Padding(
                  padding: const EdgeInsets.fromLTRB(10, 10, 10, 11),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      SizedBox.square(
                        dimension: 22,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            border: isChosen
                                ? Border.all(color: talk.strong, width: 6.5)
                                : Border.all(color: color.line, width: 2),
                          ),
                        ),
                      ),
                      const SizedBox(width: 13),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(t.theme.follow, style: TextStyles.strong),
                            Text(t.theme.followSays, style: TextStyles.hint.copyWith(color: talk.support)),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              if (themes.choice == ThemeChoice.device)
                Padding(
                  padding: const EdgeInsets.fromLTRB(45, 4, 10, 10),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      ExcludeSemantics(
                        child: Text(t.theme.night, style: TextStyles.hint.copyWith(color: talk.support)),
                      ),
                      const SizedBox(height: 7),
                      _NightDarks(themes),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _NightDarks extends StatelessWidget {
  const _NightDarks(this.themes);
  final ThemeStore themes;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    return RadioGroup<ThemeChoice>(
      groupValue: themes.darkChoice,
      onChanged: (dark) => themes.chooseDark(dark!),
      child: Semantics(
        label: t.theme.night,
        child: DecoratedBox(
          decoration: BoxDecoration(color: talk.background, borderRadius: const BorderRadius.all(Radius.circular(14))),
          child: Padding(
            padding: const EdgeInsets.all(3),
            child: Row(
              spacing: 3,
              children: [
                for (final dark in _darks)
                  Expanded(
                    child: Option(
                      dark,
                      radius: 11,
                      builder: (context, isChosen) => DecoratedBox(
                        decoration: BoxDecoration(
                          color: isChosen ? talk.answer : null,
                          borderRadius: const BorderRadius.all(Radius.circular(11)),
                          border: isChosen ? Border.all(color: color.line, width: 1.5) : null,
                        ),
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(minHeight: Sizes.touch),
                          child: Center(
                            heightFactor: 1,
                            child: Text(
                              dark.word,
                              style: TextStyles.choice.copyWith(color: isChosen ? talk.answerText : talk.support),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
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
    final talk = context.talk;
    const name = TextStyles.strong;
    return Option(
      theme,
      radius: 14,
      builder: (context, isChosen) => Stack(
        children: [
          DecoratedBox(
            decoration: BoxDecoration(
              color: color.sheet,
              borderRadius: const BorderRadius.all(Radius.circular(14)),
              border: isChosen ? Border.all(color: color.text, width: 2) : null,
            ),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(8, 8, 8, 10),
              child: Column(
                children: [
                  ThemePreview(theme.fixed!, line: talk.border),
                  const SizedBox(height: 8),
                  // Not cut, however large its letters are.
                  SizedBox(
                    height: MediaQuery.textScalerOf(context).scale(name.fontSize!) * name.height!,
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(theme.word, style: name, maxLines: 1),
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (isChosen)
            Positioned(
              top: 11,
              right: 11,
              child: SizedBox.square(
                dimension: 26,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: talk.strong,
                    border: Border.all(color: color.sheet, width: 2),
                  ),
                  child: Center(child: PicIcon(Pic.check, size: 14, stroke: 3, color: talk.strongText)),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
