import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

/// What the address asked to show, in a browser: `?only=many&theme=light&reduced`.
final _asked = kIsWeb ? Uri.base.queryParameters : const <String, String>{};
final only = _asked['only'];
final askedTheme = _asked['theme'];
final askedReduced = _asked.containsKey('reduced');

typedef Bot = ({String name, FoldieLook look});

Bot _bot(
  String name,
  FoldieShape shape,
  FoldiePaint paint,
  FoldieEyes eyes,
  FoldieMouth mouth,
  FoldieCheek cheek,
  FoldieTemperament temperament,
) => (
  name: name,
  look: FoldieLook(
    shape: shape,
    paint: paint,
    eyes: eyes,
    mouth: mouth,
    cheek: cheek,
    temperament: temperament,
  ),
);

/// The bots of the TypeScript gallery.
final family = [
  _bot('Íris', .drop, .iris, .round, .smile, .glasses, .shy),
  _bot('Bento', .ears, .peach, .round, .smile, .spot, .calm),
  _bot('Coral', .arch, .mint, .moon, .smirk, .plain, .curious),
  _bot('Pipa', .kite, .sky, .oval, .smile, .plain, .lively),
  _bot('Musgo', .pebble, .leaf, .line, .none, .plain, .calm),
  _bot('Vega', .tent, .sun, .oval, .none, .plain, .curious),
  _bot('Tomé', .sheet, .pitanga, .block, .smile, .brows, .lively),
  _bot('Nina', .loaf, .sand, .wide, .smirk, .band, .calm),
];
final byTemperament = [family[1], family[0], family[3], family[5]];

/// The app's three themes.
enum GalleryTheme {
  dark('Escuro', 0xFF17151B, 0xFF25212D, 0xFFECEAE6, 0xFFBDB9C1, 0xFFBDE384),
  blue('Azul', 0xFF0F1521, 0xFF1B2537, 0xFFFFFDF3, 0xFFB6C3DB, 0xFFA9C0FF),
  light('Claro', 0xFFEAEBEE, 0xFFFFFFFF, 0xFF1B1C20, 0xFF50545D, 0xFF1B1C20);

  const GalleryTheme(this.title, this._bg, this._card, this._text, this._muted, this._accent);

  final String title;
  final int _bg;
  final int _card;
  final int _text;
  final int _muted;
  final int _accent;

  Color get card => Color(_card);
  Color get muted => Color(_muted);

  ThemeData get data {
    final brightness = this == light ? Brightness.light : Brightness.dark;
    final scheme = ColorScheme.fromSeed(seedColor: Color(_accent), brightness: brightness);
    return ThemeData(
      colorScheme: scheme.copyWith(
        surface: Color(_bg),
        onSurface: Color(_text),
        onSurfaceVariant: Color(_muted),
        primary: Color(_accent),
      ),
      scaffoldBackgroundColor: Color(_bg),
      cardColor: Color(_card),
    );
  }
}
