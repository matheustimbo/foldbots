import '../../theme/theme.dart';
import '../../words/words.dart';

extension ThemeName on ThemeChoice {
  /// What the owner calls it. The row of the settings says it too.
  String get word => switch (this) {
    ThemeChoice.dark => t.theme.dark,
    ThemeChoice.blue => t.theme.blue,
    ThemeChoice.light => t.theme.light,
    ThemeChoice.device => t.theme.asDevice,
  };
}
