// How the page starts the app. `flutter build web` fills in the two names in braces.
{{flutter_js}}
{{flutter_build_config}}
_flutter.loader.load({
  config: {
    // A letter that the app's own fonts do not have: the engine asks here for a font that does, and never
    // the servers of a third party, which it does when this is left out. The folder has none yet, so such
    // a letter shows as a box (docs/flutter-app.md, "Letters the fonts do not have").
    fontFallbackBaseUrl: "fallback-fonts/",
  },
});
